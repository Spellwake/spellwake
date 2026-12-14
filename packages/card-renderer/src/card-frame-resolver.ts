/**
 * Declarative MTG card frame resolver for Spellwake's dynamic raster + vector compositor.
 *
 * Maps card metadata (layout, frame style, border color, mana cost, color indicator,
 * type line, oracle text, P/T, loyalty, defense) to an ordered list of canonical
 * 1062x1482 layer assets, precision alpha masks, and calibrated text/art geometry.
 */

import { MEASURED_FRAME_GEOMETRY } from "./card-frame-geometry.generated";
import {
  CARD_HEIGHT,
  CARD_SHOWCASE_FAMILIES,
  type CardShowcaseFamily,
  resolveEffectiveSecurityStamp,
  CARD_WATERMARK_IDS,
  CARD_WIDTH,
  computeSagaChapterLayout,
  planeswalkerBands,
  extractColorsFromFace,
  resolveEffectiveFaceLayout,
  type CardFaceFrameInput,
  type CardFaceRenderData,
  type CardFrameAccent,
  type CardFrameBorder,
  type CardFrameStyle,
  type CardLayoutKind,
  type CardWatermarkId,
  type CompositedFrameGeometry,
  type RectTuple,
} from "./card-frame-svg";

export type FrameColorKey =
  | "W"
  | "U"
  | "B"
  | "R"
  | "G"
  | "gold"
  | "artifact"
  | "colorless"
  | "land"
  | "vehicle";

export type DualBlendMode = "none" | "dual_gold" | "dual_hybrid" | "dual_land";

export type { RectTuple };

export type CompositorLayer =
  | {
      kind: "image";
      asset: string;
      /** Older private runtime packs may only contain the original plate. */
      fallback?: { asset: string; rect: RectTuple };
      /** Transparent ink corrections for uncalibrated print plates. */
      tints?: readonly { fill: string; rect: RectTuple }[];
      /** Copy only these registered regions of a full-size plate. */
      regions?: readonly RectTuple[];
      rect?: RectTuple;
      regionMask?: string;
      opacity?: number;
      rotationDeg?: number;
    }
  | {
      kind: "dual_split";
      leftAsset: string;
      rightAsset: string;
      featherMask: string;
      regionMask?: string;
      rect?: RectTuple;
      opacity?: number;
    }
  | {
      kind: "dual_tint";
      leftColor: string;
      rightColor: string;
      featherMask: string;
      regionMask: string;
      opacity?: number;
    }
  | {
      kind: "split_halves";
      leftAsset: string;
      rightAsset: string;
      splitX?: number;
      fuseLeftAsset?: string;
      fuseRightAsset?: string;
    }
  | {
      kind: "split_vertical";
      topAsset: string;
      bottomAsset: string;
      splitY: number;
    }
  | {
      kind: "battle_landscape";
      leftAsset: string;
      rightAsset?: string;
      featherMask?: string;
    }
  | {
      kind: "watermark";
      asset: string;
      rect: RectTuple;
      tintLeft: string;
      tintRight?: string;
      opacity?: number;
      rotationDeg?: number;
    };

export type ResolvedFrameGeometry = CompositedFrameGeometry;

export type ResolvedCardFrameSpec = {
  cacheKey: string;
  style: CardFrameStyle;
  layout: CardLayoutKind;
  borderColor: CardFrameBorder;
  primaryColor: FrameColorKey;
  secondaryColor: FrameColorKey | null;
  dualMode: DualBlendMode;
  isLegendary: boolean;
  isEnchantment: boolean;
  isVehicle: boolean;
  hasPtBox: boolean;
  layers: CompositorLayer[];
  geometry: ResolvedFrameGeometry;
};

const WUBRG_ORDER = ["W", "U", "B", "R", "G"] as const;
type WubrgColor = (typeof WUBRG_ORDER)[number];

/** Canonical WUBRG pair ordering matching Wizards of the Coast left-to-right frame pairs. */
const CANONICAL_GUILD_PAIRS: Readonly<Record<string, readonly [WubrgColor, WubrgColor]>> = {
  WU: ["W", "U"],
  UB: ["U", "B"],
  BR: ["B", "R"],
  RG: ["R", "G"],
  GW: ["G", "W"],
  WB: ["W", "B"],
  UR: ["U", "R"],
  BG: ["B", "G"],
  RW: ["R", "W"],
  GU: ["G", "U"],
};

const BASIC_LAND_COLORS: ReadonlyArray<readonly [string, WubrgColor]> = [
  ["plains", "W"],
  ["island", "U"],
  ["swamp", "B"],
  ["mountain", "R"],
  ["forest", "G"],
];

function orderGuildPair(a: WubrgColor, b: WubrgColor): readonly [WubrgColor, WubrgColor] {
  const direct = CANONICAL_GUILD_PAIRS[`${a}${b}`];
  if (direct) return direct;
  const reverse = CANONICAL_GUILD_PAIRS[`${b}${a}`];
  if (reverse) return reverse;
  return [a, b];
}

function detectLandColors(face: CardFaceRenderData): WubrgColor[] {
  const found = new Set<WubrgColor>();
  const typeLower = face.typeLine.toLowerCase();
  for (const [subtype, color] of BASIC_LAND_COLORS) {
    if (typeLower.includes(subtype)) {
      found.add(color);
    }
  }
  if (face.colorIndicator) {
    for (const c of face.colorIndicator) {
      if (c === "W" || c === "U" || c === "B" || c === "R" || c === "G") {
        found.add(c);
      }
    }
  }
  const addRegex = /add\s+([^\n.]+)/gi;
  let match: RegExpExecArray | null;
  while ((match = addRegex.exec(face.oracleText)) !== null) {
    const clause = match[1] ?? "";
    const symRegex = /\{([WUBRG](?:\/[WUBRG])?)\}/gi;
    let sym: RegExpExecArray | null;
    while ((sym = symRegex.exec(clause)) !== null) {
      for (const part of (sym[1] ?? "").toUpperCase().split("/")) {
        if (part === "W" || part === "U" || part === "B" || part === "R" || part === "G") {
          found.add(part);
        }
      }
    }
  }
  return WUBRG_ORDER.filter((c) => found.has(c));
}

function isPureHybridCost(manaCost: string | null | undefined, colors: readonly WubrgColor[]): boolean {
  if (!manaCost || colors.length !== 2) return false;
  let hasHybridTwoColor = false;
  let hasNonHybridColored = false;
  const regex = /\{([^}]+)\}/g;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(manaCost)) !== null) {
    const token = (match[1] ?? "").trim().toUpperCase();
    const parts = token.split("/");
    const coloredParts = parts.filter(
      (p): p is WubrgColor => p === "W" || p === "U" || p === "B" || p === "R" || p === "G",
    );
    if (coloredParts.length === 2) {
      hasHybridTwoColor = true;
    } else if (coloredParts.length === 1) {
      hasNonHybridColored = true;
    }
  }
  return hasHybridTwoColor && !hasNonHybridColored;
}

function resolveColorIdentity(
  face: CardFaceRenderData,
  frameAccent: CardFrameAccent,
): {
  primaryColor: FrameColorKey;
  secondaryColor: FrameColorKey | null;
  dualMode: DualBlendMode;
  isVehicle: boolean;
} {
  const typeLower = face.typeLine.toLowerCase();
  const isVehicle = typeLower.includes("vehicle");
  const isLand = typeLower.includes("land");
  const isArtifact = typeLower.includes("artifact");

  if (frameAccent !== "auto") {
    return {
      primaryColor: frameAccent,
      secondaryColor: null,
      dualMode: "none",
      isVehicle,
    };
  }

  if (isLand) {
    const landColors = detectLandColors(face);
    if (landColors.length === 1 && landColors[0]) {
      return {
        primaryColor: landColors[0],
        secondaryColor: null,
        dualMode: "dual_land",
        isVehicle: false,
      };
    }
    if (landColors.length === 2 && landColors[0] && landColors[1]) {
      const [left, right] = orderGuildPair(landColors[0], landColors[1]);
      return {
        primaryColor: left,
        secondaryColor: right,
        dualMode: "dual_land",
        isVehicle: false,
      };
    }
    return {
      primaryColor: "land",
      secondaryColor: null,
      dualMode: "none",
      isVehicle: false,
    };
  }

  const colors = extractColorsFromFace(face);
  if (colors.length === 1 && colors[0]) {
    return {
      primaryColor: colors[0],
      secondaryColor: null,
      dualMode: "none",
      isVehicle,
    };
  }
  if (colors.length === 2 && colors[0] && colors[1]) {
    const [left, right] = orderGuildPair(colors[0], colors[1]);
    return {
      primaryColor: left,
      secondaryColor: right,
      dualMode: isPureHybridCost(face.manaCost, colors) ? "dual_hybrid" : "dual_gold",
      isVehicle,
    };
  }
  if (colors.length >= 3) {
    return {
      primaryColor: "gold",
      secondaryColor: null,
      dualMode: "none",
      isVehicle,
    };
  }
  if (isVehicle) {
    return {
      primaryColor: "vehicle",
      secondaryColor: null,
      dualMode: "none",
      isVehicle: true,
    };
  }
  if (isArtifact) {
    return {
      primaryColor: "artifact",
      secondaryColor: null,
      dualMode: "none",
      isVehicle: false,
    };
  }
  return {
    primaryColor: "colorless",
    secondaryColor: null,
    dualMode: "none",
    isVehicle: false,
  };
}

function mapAssetColor(color: FrameColorKey, supportsLand: boolean, supportsVehicle: boolean): string {
  if (color === "vehicle") return supportsVehicle ? "vehicle" : "artifact";
  if (color === "land") return supportsLand ? "land" : "colorless";
  return color;
}

function hasStationPlate(style: CardFrameStyle): boolean {
  return style !== "extended" && style !== "borderless" && style !== "showcase" && style !== "full_art";
}

function adventurePlate(color: string): string {
  return color === "W" ? "corrections/adventure-W.webp" : `adventure/base/${color}.webp`;
}

function mapCrownColor(color: FrameColorKey, isNyx: boolean): string {
  if (color === "vehicle") return "artifact";
  if (isNyx) {
    if (color === "colorless" || color === "land") return "artifact";
    return color;
  }
  return color;
}

function mapNyxColor(color: FrameColorKey): string {
  if (color === "vehicle" || color === "land") return "artifact";
  return color;
}

function mapPtColor(color: FrameColorKey, dualMode: DualBlendMode, isVehicle: boolean): string {
  if (isVehicle) return "vehicle";
  if (dualMode === "dual_gold") return "gold";
  if (dualMode === "dual_land") return "land";
  if (dualMode === "dual_hybrid") return "W";
  return color;
}

const WATERMARK_TINTS: Readonly<Record<FrameColorKey, string>> = {
  W: "#c4b68c",
  U: "#5d9bd1",
  B: "#7d777c",
  R: "#db7154",
  G: "#64a678",
  gold: "#c2a85c",
  artifact: "#8b8f96",
  colorless: "#8e8a84",
  land: "#9a8f7e",
  vehicle: "#8f7a62",
};

function normalizeWatermarkId(raw: string | null | undefined): CardWatermarkId | null {
  if (!raw) return null;
  const clean = raw.trim().toLowerCase();
  if (clean === "set" || clean === "mh2" || clean === "planeswalker") {
    return "planeswalker";
  }
  return (CARD_WATERMARK_IDS as readonly string[]).includes(clean)
    ? (clean as CardWatermarkId)
    : null;
}

const BORDER_FOOTER_INKS: Record<CardFrameBorder, { ink: string; muted: string }> = {
  black: { ink: "#f5f3ee", muted: "#e2ddd4" },
  // M15 white/silver border overlays preserve the dark bottom collector arch (#14120e),
  // so footer typography stays crisp light ink for full legibility.
  white: { ink: "#f5f3ee", muted: "#e2ddd4" },
  silver: { ink: "#f5f3ee", muted: "#e2ddd4" },
  gold: { ink: "#1f1709", muted: "#4d3b18" },
};

const UNIFIED_PT_RECT: RectTuple = [793, 1317, 214, 106];
const UNIFIED_PT_TEXT_CENTER: readonly [number, number] = [913, 1381];
const PRINTED_RULES_INK = "#25221e";
const PRINTED_FLAVOR_INK = "#25221e";

function buildGeometry(
  layout: CardLayoutKind,
  style: CardFrameStyle,
  borderColor: CardFrameBorder,
  primaryColor: FrameColorKey,
  dualMode: DualBlendMode,
  options: {
    isThreeAbilityPw?: boolean;
    isFullArtBasic?: boolean;
    isBattle?: boolean;
  } = {},
): ResolvedFrameGeometry {
  const footer = BORDER_FOOTER_INKS[borderColor];
  const isRetro = style === "retro" && layout !== "planeswalker" && layout !== "saga" && layout !== "split";
  const isBorderless = style === "borderless";
  const isFullArt = style === "full_art";
  const isExtended = style === "extended";
  const isShowcase = style === "showcase";

  if (options.isBattle) {
    return {
      artRect: [117, 40, 1324, 982],
      illustrationRect: [131, 151, 1308, 445],
      artClipRadius: 0,
      titleX: 262,
      titleBaselineY: 110,
      manaRightX: 1378,
      manaCenterY: 95,
      manaSymbolSize: 46,
      typeX: 204,
      typeBaselineY: 674,
      rarityCenterX: 1352,
      rarityCenterY: 662,
      indicatorCenterX: 218,
      indicatorCenterY: 662,
      rulesRect: [204, 722, 1172, 290],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [1392.5, 971.5],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#f5f0e6",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "planeswalker") {
    const isPwBorderless = isBorderless || isFullArt;
    const is3Ab = Boolean(options.isThreeAbilityPw);
    const lift = isPwBorderless && !is3Ab ? 100 : 0;
    return {
      artRect: isPwBorderless
        ? [0, 0, CARD_WIDTH, CARD_HEIGHT]
        : is3Ab
          ? [77, 151, 901, 666]
          : [77, 151, 901, 565],
      artClipRadius: isPwBorderless ? 50 : 0,
      titleX: 89,
      titleBaselineY: 108,
      manaRightX: 980,
      manaCenterY: 93,
      manaSymbolSize: 52,
      typeX: 89,
      typeBaselineY: isPwBorderless ? 887 - lift : is3Ab ? 889 : 790,
      rarityCenterX: 950,
      rarityCenterY: isPwBorderless ? 870 - lift : is3Ab ? 876 : 777,
      indicatorCenterX: 106,
      indicatorCenterY: isPwBorderless ? 870 - lift : is3Ab ? 876 : 777,
      rulesRect: isPwBorderless
        ? [149, 926 - lift, 817, 424 + lift]
        : is3Ab
          ? [148, 926, 826, 420]
          : [148, 826, 826, 514],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: is3Ab && !isPwBorderless ? [934, 1367] : [936, 1367],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: style !== "modern_2003" && style !== "retro",
      isRetroTypography: false,
    };
  }

  if (layout === "token" && !isRetro && !isBorderless) {
    // M21 Full-Art Creature Token: white tokens have an off-white top title bar (dark ink),
    // while U/B/R/G/gold/artifact/colorless/land tokens have dark metallic title bars (ivory ink).
    const isLightTokenTitle = primaryColor === "W";
    return {
      artRect: [42, 42, 978, 1326],
      illustrationRect: [45, 173, 971, 809],
      artClipRadius: 16,
      titleX: 531,
      titleBaselineY: 127,
      manaRightX: 964,
      manaCenterY: 110,
      manaSymbolSize: 46,
      typeX: 90,
      typeBaselineY: 1054,
      rarityCenterX: 944,
      rarityCenterY: 1039,
      indicatorCenterX: 106,
      indicatorCenterY: 1039,
      rulesRect: [88, 1086, 882, 274],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: isLightTokenTitle ? "#110f0d" : "#f3e5c3",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (options.isFullArtBasic) {
    return {
      artRect: [82, 166, 898, 1054],
      illustrationRect: [86, 170, 891, 972],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 128,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 1267,
      rarityCenterX: 944,
      rarityCenterY: 1253,
      indicatorCenterX: 106,
      indicatorCenterY: 1253,
      rulesRect: [86, 1158, 890, 178],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "leveler") {
    return {
      artRect: [84, 169, 894, 651],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 880,
      indicatorCenterX: 106,
      indicatorCenterY: 880,
      rulesRect: [86, 932, 890, 428],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: [...MEASURED_FRAME_GEOMETRY.leveler.band1PtCenter],
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "aftermath") {
    return {
      artRect: [82, 168, 898, 328],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 48,
      typeX: 90,
      typeBaselineY: 562,
      rarityCenterX: 948,
      rarityCenterY: 546,
      indicatorCenterX: 106,
      indicatorCenterY: 546,
      rulesRect: [...MEASURED_FRAME_GEOMETRY.aftermath.topRulesRect],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "flip") {
    return {
      artRect: [...MEASURED_FRAME_GEOMETRY.flip.artRect],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 109,
      manaRightX: 983,
      manaCenterY: 93,
      manaSymbolSize: 44,
      typeX: 90,
      typeBaselineY: 400,
      rarityCenterX: 954,
      rarityCenterY: 1396,
      indicatorCenterX: 106,
      indicatorCenterY: 386,
      rulesRect: [...MEASURED_FRAME_GEOMETRY.flip.rulesRect],
      ptRect: [793, 336, 214, 106],
      ptTextCenter: [908, 397],
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "station" && hasStationPlate(style)) {
    return {
      artRect: [42, 42, 978, 1332],
      artClipRadius: 20,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 880,
      indicatorCenterX: 106,
      indicatorCenterY: 880,
      rulesRect: [86, 926, 890, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: [902, 1314],
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#f7f5f0",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "room") {
    return {
      artRect: [148, 146, 1252, 432],
      artClipRadius: 0,
      titleX: 154,
      titleBaselineY: 108,
      manaRightX: 720,
      manaCenterY: 90,
      manaSymbolSize: 44,
      typeX: 158,
      typeBaselineY: 616,
      rarityCenterX: 1374,
      rarityCenterY: 603,
      indicatorCenterX: 158,
      indicatorCenterY: 603,
      rulesRect: [...MEASURED_FRAME_GEOMETRY.room.leftDoorRect],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#f5f3ee",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "emblem") {
    return {
      artRect: [152, 178, 758, 806],
      artClipRadius: 0,
      titleX: 531,
      titleBaselineY: 130,
      manaRightX: 964,
      manaCenterY: 112,
      manaSymbolSize: 46,
      typeX: 90,
      typeBaselineY: 1060,
      rarityCenterX: 944,
      rarityCenterY: 1044,
      indicatorCenterX: 106,
      indicatorCenterY: 1044,
      rulesRect: [...MEASURED_FRAME_GEOMETRY.emblem.rulesRect],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#f3efe6",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "class" || layout === "case") {
    return {
      artRect: [82, 167, 447, 1075],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 1312,
      rarityCenterX: 950,
      rarityCenterY: 1295,
      indicatorCenterX: 106,
      indicatorCenterY: 1295,
      rulesRect: [...MEASURED_FRAME_GEOMETRY.classCase.rulesRect],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "saga") {
    return {
      artRect: [533, 167, 445, 1073],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 1312,
      rarityCenterX: 950,
      rarityCenterY: 1298,
      indicatorCenterX: 106,
      indicatorCenterY: 1298,
      rulesRect: [86, 172, 438, 1072],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (layout === "plane" || layout === "phenomenon") {
    return {
      artRect: [44, 44, 1394, 974],
      artClipRadius: 22,
      titleX: 140,
      titleBaselineY: 109,
      manaRightX: 1340,
      manaCenterY: 94,
      manaSymbolSize: 44,
      typeX: 340,
      typeBaselineY: 741,
      rarityCenterX: 1138,
      rarityCenterY: 729,
      indicatorCenterX: 360,
      indicatorCenterY: 729,
      rulesRect: [152, 764, 1178, 228],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#141210",
      typeInk: "#141210",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#141210",
      footerInk: "#f5f3ee",
      footerMuted: "#d8d3c8",
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "dungeon") {
    return {
      artRect: [92, 200, 878, 1094],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 124,
      manaRightX: 980,
      manaCenterY: 106,
      manaSymbolSize: 46,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 880,
      indicatorCenterX: 106,
      indicatorCenterY: 880,
      rulesRect: [92, 200, 878, 1094],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#f6f3ea",
      typeInk: "#f6f3ea",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#141210",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: true,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "scheme") {
    return {
      artRect: [110, 146, 842, 816],
      artClipRadius: 0,
      titleX: 150,
      titleBaselineY: 138,
      manaRightX: 910,
      manaCenterY: 120,
      manaSymbolSize: 44,
      typeX: 152,
      typeBaselineY: 1012,
      rarityCenterX: 882,
      rarityCenterY: 997,
      indicatorCenterX: 168,
      indicatorCenterY: 997,
      rulesRect: [140, 1034, 782, 316],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#141210",
      typeInk: "#141210",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#141210",
      footerInk: "#f5f3ee",
      footerMuted: "#d8d3c8",
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "conspiracy") {
    return {
      artRect: [82, 164, 898, 668],
      artClipRadius: 0,
      titleX: 94,
      titleBaselineY: 126,
      manaRightX: 928,
      manaCenterY: 108,
      manaSymbolSize: 48,
      typeX: 94,
      typeBaselineY: 893,
      rarityCenterX: 882,
      rarityCenterY: 879,
      indicatorCenterX: 110,
      indicatorCenterY: 879,
      rulesRect: [92, 938, 878, 424],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#141210",
      typeInk: "#141210",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#141210",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (layout === "meld") {
    return {
      artRect: [84, 166, 894, 662],
      artClipRadius: 0,
      titleX: 94,
      titleBaselineY: 124,
      manaRightX: 983,
      manaCenterY: 108,
      manaSymbolSize: 48,
      typeX: 92,
      typeBaselineY: 888,
      rarityCenterX: 950,
      rarityCenterY: 875,
      indicatorCenterX: 108,
      indicatorCenterY: 875,
      rulesRect: [88, 930, 882, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (style === "modern_2003") {
    const isLight2003Footer =
      dualMode !== "none" ||
      primaryColor === "W" ||
      primaryColor === "gold" ||
      primaryColor === "artifact" ||
      primaryColor === "colorless" ||
      primaryColor === "land";
    return {
      artRect: [92, 177, 878, 643],
      artClipRadius: 0,
      titleX: 98,
      titleBaselineY: 132,
      manaRightX: 974,
      manaCenterY: 113,
      manaSymbolSize: 47,
      typeX: 98,
      typeBaselineY: 888,
      rarityCenterX: 944,
      rarityCenterY: 874,
      indicatorCenterX: 114,
      indicatorCenterY: 874,
      rulesRect: [94, 932, 874, 410],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: isLight2003Footer ? "#1d1a16" : footer.ink,
      footerMuted: isLight2003Footer ? "#4b4338" : footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (style === "future_sight") {
    const isLightFuture =
      dualMode !== "none" ||
      primaryColor === "W" ||
      primaryColor === "gold" ||
      primaryColor === "artifact" ||
      primaryColor === "colorless" ||
      primaryColor === "land";
    return {
      artRect: [86, 138, 924, 718],
      artClipRadius: 0,
      titleX: 186,
      titleBaselineY: 120,
      manaRightX: 970,
      manaCenterY: 102,
      manaSymbolSize: 48,
      typeX: 118,
      typeBaselineY: 884,
      rarityCenterX: 966,
      rarityCenterY: 874,
      indicatorCenterX: 124,
      indicatorCenterY: 874,
      rulesRect: [106, 926, 864, 412],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: isLightFuture ? "#110f0d" : "#f7f4ec",
      typeInk: isLightFuture ? "#110f0d" : "#f7f4ec",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: isLightFuture ? "#1d1a16" : footer.ink,
      footerMuted: isLightFuture ? "#4b4338" : footer.muted,
      isDarkBox: false,
      hasHeaderShadow: !isLightFuture,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (style === "textless") {
    return {
      artRect: [82, 168, 898, 1185],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 128,
      manaRightX: 983,
      manaCenterY: 110,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 880,
      indicatorCenterX: 106,
      indicatorCenterY: 880,
      rulesRect: [88, 930, 882, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#f7f4ec",
      typeInk: "#f7f4ec",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: true,
      showHoloStamp: false,
      isRetroTypography: false,
    };
  }

  if (isRetro) {
    // Measured inner edges on the 1062 by 1482 masters, after registration.
    // A red double keyline needs a little more clearance than the blue bevel.
    const base = dualMode !== "none" ? "gold" : mapAssetColor(primaryColor, true, false);
    const inset = base === "R" ? 132
      : base === "B" || base === "G" ? 122
      : base === "W" || base === "land" ? 118 : 108;
    // The reprint plates share a registered 815 × 655 aperture. Include
    // a pixel of bleed on every side, including the antialiased bevel.
    const artRect: RectTuple = base === "land" || base === "colorless"
      ? [112, 141, 840, 669]
      : [123, 146, 817, 658];
    const headerInk = "#f7f1e3";
    return {
      artRect,
      artClipRadius: 0,
      titleX: 108,
      titleBaselineY: 120,
      manaRightX: 974,
      manaCenterY: 100,
      manaSymbolSize: 48,
      typeX: 108,
      typeBaselineY: 867,
      rarityCenterX: 944,
      rarityCenterY: 852,
      indicatorCenterX: 122,
      indicatorCenterY: 852,
      rulesRect: [inset, 895, 1062 - 2 * inset, 420],
      ptRect: [812, 1336, 174, 80],
      ptTextCenter: [976, 1382],
      loyaltyCenter: [914, 1372],
      holoCenter: [531, 1380],
      titleInk: headerInk,
      typeInk: headerInk,
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: headerInk,
      footerInk: "#f5efe0",
      footerMuted: "#ded7c8",
      isDarkBox: false,
      hasHeaderShadow: true,
      showHoloStamp: false,
      isRetroTypography: true,
    };
  }

  if (isBorderless) {
    return {
      artRect: [0, 0, CARD_WIDTH, CARD_HEIGHT],
      artClipRadius: 50,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 880,
      indicatorCenterX: 106,
      indicatorCenterY: 880,
      rulesRect: [88, 930, 882, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#f8f6f0",
      typeInk: "#f8f6f0",
      boxInk: "#f8f6f0",
      flavorInk: "#f0eee8",
      ptInk: "#f8f6f0",
      footerInk: "#f5f3ee",
      footerMuted: "#e2ddd4",
      isDarkBox: true,
      hasHeaderShadow: true,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (isFullArt) {
    const darkTitleBar = primaryColor !== "W";
    return {
      artRect: [42, 42, 978, 1326],
      artClipRadius: 24,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 1054,
      rarityCenterX: 950,
      rarityCenterY: 1039,
      indicatorCenterX: 106,
      indicatorCenterY: 1039,
      rulesRect: [88, 1086, 882, 274],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: darkTitleBar ? "#f5f0e6" : "#110f0d",
      typeInk: "#110f0d",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: primaryColor === "vehicle" ? "#f6f0e4" : "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (isExtended) {
    return {
      artRect: [0, 124, CARD_WIDTH, 730],
      artClipRadius: 0,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 878,
      indicatorCenterX: 106,
      indicatorCenterY: 878,
      rulesRect: [88, 930, 882, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#f5f0e6",
      boxInk: PRINTED_RULES_INK,
      flavorInk: PRINTED_FLAVOR_INK,
      ptInk: primaryColor === "vehicle" ? "#f6f0e4" : "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: false,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  if (isShowcase) {
    // Wilds of Eldraine: Enchanting Tales (WOT) full-bleed translucent filigree frame:
    // dark text on light title/type bars, crisp white text over translucent deep-tinted rules box.
    return {
      artRect: [0, 0, CARD_WIDTH, CARD_HEIGHT],
      artClipRadius: 50,
      titleX: 90,
      titleBaselineY: 129,
      manaRightX: 983,
      manaCenterY: 110.5,
      manaSymbolSize: 49,
      typeX: 90,
      typeBaselineY: 893,
      rarityCenterX: 950,
      rarityCenterY: 878,
      indicatorCenterX: 106,
      indicatorCenterY: 878,
      rulesRect: [88, 930, 882, 434],
      ptRect: UNIFIED_PT_RECT,
      ptTextCenter: UNIFIED_PT_TEXT_CENTER,
      loyaltyCenter: [925, 1372],
      holoCenter: [531, 1380],
      titleInk: "#110f0d",
      typeInk: "#110f0d",
      boxInk: "#f6f5f2",
      flavorInk: "#eef0f4",
      ptInk: primaryColor === "vehicle" ? "#f6f0e4" : "#110f0d",
      footerInk: footer.ink,
      footerMuted: footer.muted,
      isDarkBox: true,
      hasHeaderShadow: false,
      showHoloStamp: true,
      isRetroTypography: false,
    };
  }

  // Standard Modern M15, Adventure, Transform, Modal DFC, and Enchanting Tales Showcase
  return {
    artRect: [85, 170, 892, 651],
    artClipRadius: 0,
    titleX: 90,
    titleBaselineY: 129,
    manaRightX: 983,
    manaCenterY: 110.5,
    manaSymbolSize: 49,
    typeX: 90,
    typeBaselineY: 893,
    rarityCenterX: 950,
    rarityCenterY: 880,
    indicatorCenterX: 106,
    indicatorCenterY: 880,
    rulesRect: [88, 930, 882, 434],
    ptRect: UNIFIED_PT_RECT,
    ptTextCenter: UNIFIED_PT_TEXT_CENTER,
    loyaltyCenter: [925, 1372],
    holoCenter: layout === "adventure" ? [530, 1380] : [531, 1380],
    titleInk: "#110f0d",
    typeInk: "#110f0d",
    boxInk: PRINTED_RULES_INK,
    flavorInk: PRINTED_FLAVOR_INK,
    ptInk: primaryColor === "vehicle" ? "#f6f0e4" : "#110f0d",
    footerInk: footer.ink,
    footerMuted: footer.muted,
    isDarkBox: false,
    hasHeaderShadow: false,
    showHoloStamp: true,
    isRetroTypography: false,
  };
}

/** Only offer the treatment for frames with a matching plate or side overlay. */
export function supportsNyxFrame(input: CardFaceFrameInput): boolean {
  const layout = resolveEffectiveFaceLayout(input.layout, input.face, input.secondaryFace);
  if (layout === "saga") return true;
  return (input.frameStyle ?? "modern") === "modern" &&
    !input.face.defense?.trim() && !/\bbattle\b/i.test(input.face.typeLine) &&
    ["normal", "modal_dfc", "transform", "adventure", "omen", "prototype", "leveler", "mutate"].includes(layout);
}

// The optional Showcase pack contains full-canvas layers, including its
// own stat badges and some separate top bars and stamp surrounds.
function showcaseColor(color: FrameColorKey): string {
  if (color === "gold") return "M";
  if (color === "artifact" || color === "vehicle") return "A";
  if (color === "land" || color === "colorless") return "C";
  return color;
}

function addShowcaseLayers(
  layers: CompositorLayer[],
  family: CardShowcaseFamily,
  primary: FrameColorKey,
  secondary: FrameColorKey | null,
  dualMode: DualBlendMode,
  legendary: boolean,
  stamped: boolean,
  stats: boolean,
): void {
  const root = `showcase/${family}`;
  const split = secondary && (dualMode === "dual_hybrid" ||
    ["memory", "fable", "stronghold", "ring", "invocation"].includes(family));
  const color = dualMode === "dual_gold" ? "M" : showcaseColor(primary);
  if (family === "archive") {
    for (const box of ["namebox", "typebox", "textbox"]) {
      layers.push({ kind: "image", asset: `${root}/${box}.webp` });
    }
  }
  function add(part: string): void {
    if (secondary && split && part !== "pt") {
      layers.push({
        kind: "dual_split",
        leftAsset: `${root}/${part}/${showcaseColor(primary)}.webp`,
        rightAsset: `${root}/${part}/${showcaseColor(secondary)}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      const key = family === "invocation" && color === "A" ? "C" : color;
      layers.push({ kind: "image", asset: `${root}/${part}/${key}.webp` });
    }
  }
  add("card");
  if (family === "invocation") {
    if (stats) layers.push({ kind: "image", asset: `${root}/pt.webp`, rect: [901, 1196, 91, 201] });
    return;
  }
  if (legendary) add("crown");
  else if (family === "stronghold" || family === "elemental") add("noncrown");
  if (family === "fable") add(stamped ? "stamp" : "nonstamp");
  if (family === "ring" && stamped) add("stamp");
  if (family === "panel" && !stamped) add("nonstamp");
  if (family === "ring" && dualMode === "dual_gold") {
    // Keep both colored rails around the circular art window, with gold bars and rules.
    layers.push({
      kind: "image", asset: `${root}/card/M.webp`,
      regions: [[70, 60, 920, 94], [71, 825, 920, 547]],
    });
  }
  if (stats) add("pt");
}

function alignShowcase(g: CompositedFrameGeometry, family: CardShowcaseFamily): void {
  const light = "#fffaf0";
  const dark = "#151311";
  g.showcaseFamily = family;
  g.boxInk = g.flavorInk = dark;
  g.isDarkBox = false;
  g.rulesRect = [95, 945, 872, 383];
  switch (family) {
    case "archive":
      g.titleX = g.typeX = 92;
      g.ptTextCenter = [904, 1405];
      break;
    case "invocation":
      g.titleX = 100;
      g.titleBaselineY = 147;
      g.manaCenterY = 123;
      g.artRect = [120, 220, 822, 586];
      g.artClipRadius = 0;
      g.rulesRect = [101, 977, 784, 365];
      g.ptTextCenter = [946, 1277];
      break;
    case "memory":
      g.titleX = 80;
      g.typeX = 77;
      g.typeInk = g.ptInk = light;
      g.ptTextCenter = [909, 1371];
      g.rulesRect = [81, 946, 900, 371];
      break;
    case "fable":
      g.titleBaselineY = 138;
      g.manaCenterY = 118;
      g.ptTextCenter = [908, 1374];
      break;
    case "ring":
      g.titleInk = g.typeInk = g.ptInk = light;
      break;
    case "dragon":
      g.typeInk = g.ptInk = light;
      g.titleBaselineY = 142;
      g.manaCenterY = 122;
      g.rulesRect = [101, 979, 860, 343];
      break;
    case "stronghold":
      g.titleBaselineY = 119;
      g.manaCenterY = 100;
      break;
    case "elemental":
      g.titleInk = g.typeInk = light;
      g.typeX = 156;
      break;
    case "panel":
      g.titleInk = g.typeInk = light;
      g.typeX = g.titleX = 66;
      g.typeBaselineY = 870;
      g.rarityCenterY = g.indicatorCenterY = 850;
      g.rulesRect = [77, 942, 908, 375];
      break;
  }
}

/**
 * Resolve a card face input into a deterministic compositor layer stack and geometry spec.
 * Pure function with zero DOM or network access; safe for unit tests and SSR.
 */
export function resolveCardFrameSpec(input: CardFaceFrameInput): ResolvedCardFrameSpec {
  const style: CardFrameStyle = input.frameStyle ?? "modern";
  const borderColor: CardFrameBorder = input.borderColor ?? "black";
  const layout: CardLayoutKind = resolveEffectiveFaceLayout(
    input.layout,
    input.face,
    input.secondaryFace,
  );
  const typeLower = input.face.typeLine.toLowerCase();
  const oracleText = input.face.oracleText ?? "";
  const effects = new Set(input.frameEffects ?? []);
  const isLegendary = typeLower.includes("legendary");
  const isSnow = typeLower.includes("snow") || effects.has("snow");
  const isDevoid = effects.has("devoid") || /^Devoid\b/im.test(oracleText);
  const isMiracle = effects.has("miracle") || /^Miracle\s+\{/im.test(oracleText);
  const isCompanion = effects.has("companion") || /^Companion\s*[—–-]/im.test(oracleText);
  const isUniversesBeyond = effects.has("universesbeyond");
  const isDualTypeEnchantment =
    typeLower.includes("enchantment") &&
    (typeLower.includes("creature") ||
      typeLower.includes("artifact") ||
      typeLower.includes("land") ||
      typeLower.includes("planeswalker") ||
      typeLower.includes("battle"));
  const hasNyxMarker = effects.has("nyxtouched") || effects.has("enchantment");
  const isEnchantment =
    (hasNyxMarker || (isDualTypeEnchantment && layout !== "saga")) &&
    layout !== "class" &&
    layout !== "case" &&
    layout !== "room";
  const isBattle = /\bbattle\b/.test(typeLower) || Boolean(input.face.defense?.trim());
  const isFullArtBasic =
    style === "full_art" && typeLower.includes("basic") && typeLower.includes("land");
  const isTokenFrame = layout === "token" && style !== "retro" && style !== "borderless";
  const isEmblemFrame = layout === "emblem";
  const otherAccent = input.secondaryFrameAccent ?? "auto";
  const isRoomSplit = layout === "room" && Boolean(input.secondaryFace);
  const isFuseSplit =
    layout === "split" &&
    Boolean(input.secondaryFace) &&
    (/\bFuse\b/i.test(input.face.oracleText) || /\bFuse\b/i.test(input.secondaryFace!.oracleText));
  const pwBands = layout === "planeswalker"
    ? planeswalkerBands(input.face.oracleText, style === "borderless" || style === "full_art")
    : [];
  const isThreeAbilityPw = layout === "planeswalker" && pwBands.length <= 3;
  const isNonCreaturePw =
    layout === "planeswalker" &&
    !input.face.typeLine.toLowerCase().includes("creature");
  const hasPtBox =
    !isNonCreaturePw &&
    Boolean(input.face.power?.trim() || input.face.toughness?.trim());

  const { primaryColor, secondaryColor, dualMode, isVehicle } = resolveColorIdentity(
    input.face,
    input.frameAccent ?? "auto",
  );

  const coloredArtifact = /\bartifact\b/.test(typeLower) && !isVehicle &&
    (input.frameAccent ?? "auto") === "auto" && /^[WUBRG]$/.test(primaryColor) && !secondaryColor;
  const layers: CompositorLayer[] = [];
  let darkReverseBars = false;
  const family = style === "showcase" && layout === "normal" && !isBattle &&
    input.showcaseFamily && CARD_SHOWCASE_FAMILIES.includes(input.showcaseFamily)
    ? input.showcaseFamily : null;

  if (isBattle) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "battle_landscape",
        leftAsset: `battle/base/${c1}.webp`,
        rightAsset: `battle/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({
        kind: "battle_landscape",
        leftAsset: `battle/base/${c1}.webp`,
      });
    }
  } else if (layout === "aftermath" && input.secondaryFace) {
    const topId = resolveColorIdentity(input.face, input.frameAccent ?? "auto");
    const botId = resolveColorIdentity(input.secondaryFace, otherAccent);
    const topKey = topId.secondaryColor ? "gold" : mapAssetColor(topId.primaryColor, false, false);
    const botKey = botId.secondaryColor ? "gold" : mapAssetColor(botId.primaryColor, false, false);
    if (topKey === botKey) {
      layers.push({ kind: "image", asset: `aftermath/base/${topKey}.webp` });
    } else {
      layers.push({
        kind: "split_vertical",
        topAsset: `aftermath/base/${topKey}.webp`,
        bottomAsset: `aftermath/base/${botKey}.webp`,
        splitY: 772,
      });
    }
  } else if (layout === "flip") {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `flip/base/${c1}.webp`,
        rightAsset: `flip/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `flip/base/${c1}.webp` });
    }
  } else if (layout === "leveler") {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `leveler/base/${c1}.webp`,
        rightAsset: `leveler/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `leveler/base/${c1}.webp` });
    }
  } else if (layout === "station" && hasStationPlate(style)) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `station/base/${c1}.webp`,
        rightAsset: `station/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `station/base/${c1}.webp` });
    }
  } else if (isRoomSplit && input.secondaryFace) {
    const leftId = resolveColorIdentity(input.face, input.frameAccent ?? "auto");
    const rightId = resolveColorIdentity(input.secondaryFace, otherAccent);
    const leftKey = leftId.secondaryColor ? "gold" : mapAssetColor(leftId.primaryColor, false, false);
    const rightKey = rightId.secondaryColor ? "gold" : mapAssetColor(rightId.primaryColor, false, false);
    layers.push({
      kind: "split_halves",
      leftAsset: `room/base/${leftKey}.webp`,
      rightAsset: `room/base/${rightKey}.webp`,
      splitX: 776,
    });
  } else if (layout === "split" && input.secondaryFace) {
    const leftId = resolveColorIdentity(input.face, input.frameAccent ?? "auto");
    const rightId = resolveColorIdentity(input.secondaryFace, otherAccent);
    const leftKey = leftId.secondaryColor ? "gold" : mapAssetColor(leftId.primaryColor, false, false);
    const rightKey = rightId.secondaryColor ? "gold" : mapAssetColor(rightId.primaryColor, false, false);
    // The legacy colorless file contains a Room divider. Use the neutral split plate.
    const splitLeftKey = leftKey === "colorless" ? "artifact" : leftKey;
    const splitRightKey = rightKey === "colorless" ? "artifact" : rightKey;
    layers.push({
      kind: "split_halves",
      leftAsset: `split/base/${splitLeftKey}.webp`,
      rightAsset: `split/base/${splitRightKey}.webp`,
      ...(isFuseSplit
        ? {
            fuseLeftAsset: `fuse/bar/${splitLeftKey}.webp`,
            fuseRightAsset: `fuse/bar/${splitRightKey}.webp`,
          }
        : {}),
    });
  } else if (layout === "planeswalker") {
    const isPwBorderless = style === "borderless" || style === "full_art";
    const folder = isPwBorderless
      ? "planeswalker/borderless"
      : isThreeAbilityPw
        ? "planeswalker/base3"
        : "planeswalker/base";
    const left = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const right = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `${folder}/${left}.webp`,
        rightAsset: `${folder}/${right}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
      // Keep the two colored rails and the shared gold bars as distinct plates.
      if (dualMode === "dual_gold") {
        layers.push({
          kind: "image",
          asset: `${folder}/gold.webp`,
          regions: [[64, 52, 936, 82], [64, isThreeAbilityPw ? 831 : 730, 936, 83]],
        });
      }
    } else {
      layers.push({ kind: "image", asset: `${folder}/${left}.webp` });
    }
    for (const band of pwBands) {
      if (!band.badge) continue;
      const kind = band.badge.startsWith("+") ? "plus" : band.badge.startsWith("−") ? "minus" : "zero";
      layers.push({
        kind: "image",
        asset: `planeswalker/loyalty/${kind}.webp`,
        rect: [34, band.cy - 46, 120, 92],
      });
    }
  } else if (isEmblemFrame) {
    layers.push({ kind: "image", asset: "emblem/base.webp" });
  } else if (layout === "plane" || layout === "phenomenon") {
    layers.push({ kind: "battle_landscape", leftAsset: "planechase/base.webp" });
  } else if (layout === "dungeon") {
    layers.push({ kind: "image", asset: "dungeon/base.webp" });
  } else if (layout === "scheme") {
    layers.push({ kind: "image", asset: "scheme/base.webp" });
  } else if (layout === "conspiracy") {
    layers.push({ kind: "image", asset: "conspiracy/base.webp" });
  } else if (layout === "meld") {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `meld/base/${c1}.webp`,
        rightAsset: `meld/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `meld/base/${c1}.webp` });
    }
  } else if (layout === "class" || layout === "case") {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `class/base/${c1}.webp`,
        rightAsset: `class/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `class/base/${c1}.webp` });
    }
  } else if (layout === "omen" && input.secondaryFace) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `omen/base/${c1}.webp`,
        rightAsset: `omen/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `omen/base/${c1}.webp` });
    }
  } else if (isTokenFrame) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `token/base/${c1}.webp`,
        rightAsset: `token/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `token/base/${c1}.webp` });
    }
  } else if (isFullArtBasic) {
    const c1 = mapAssetColor(primaryColor, true, false);
    layers.push({ kind: "image", asset: `full_art_basic/base/${c1}.webp` });
  } else if (layout === "saga") {
    // Saga sides extend around a vertical illustration. The regular Nyx
    // overlay crosses its chapter panel, so choose a whole Saga plate.
    const sagaPlate = (color: FrameColorKey) => {
      const key = mapAssetColor(color, false, false);
      if (hasNyxMarker && ["W", "U", "R", "G"].includes(key)) {
        return `corrections/saga-nyx-${key}.webp`;
      }
      if (key === "R" && input.layout !== "transform" && input.layout !== "modal_dfc") {
        return "corrections/saga-R.webp";
      }
      return `saga/base/${key}.webp`;
    };
    if (secondaryColor) {
      layers.push({
        kind: "dual_split",
        leftAsset: sagaPlate(primaryColor),
        rightAsset: sagaPlate(secondaryColor),
        featherMask: "masks/right-half-feather.png",
      });
      if (dualMode === "dual_gold") {
        layers.push({
          kind: "image",
          asset: "corrections/saga-gold.webp",
          regions: [[69, 63, 924, 94], [69, 1251, 924, 94]],
        });
      }
    } else {
      layers.push({ kind: "image", asset: sagaPlate(primaryColor) });
      // No separate black or colorless Saga master is available. Keep
      // the starfield on the outer rails, clear of the chapter column.
      if (hasNyxMarker && !["W", "U", "R", "G"].includes(primaryColor)) {
        layers.push({
          kind: "image",
          asset: `nyx/sides/${mapNyxColor(primaryColor)}.webp`,
          regions: [[45, 42, 972, 20], [995, 72, 24, 1240]],
        });
      }
    }
  } else if (layout === "adventure" && input.secondaryFace) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: adventurePlate(c1),
        rightAsset: adventurePlate(c2),
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: adventurePlate(c1) });
    }
  } else if (style === "retro") {
    const c1 = secondaryColor ? "gold" : mapAssetColor(primaryColor, true, false);
    const base = `retro/base/${c1}.webp`;
    if (c1 === "land" || c1 === "colorless") {
      layers.push({ kind: "image", asset: base });
    } else {
      // The legacy black, red and green masters have a narrower window
      // than the other legacy plates, and need no horizontal inset.
      const narrow = c1 === "R" || c1 === "G" || c1 === "B";
      // Calibrate the rim and paper separately. The brown and gold scans
      // are dark, while the blue rules paper has a green cast.
      const tint = c1 === "artifact" ? ["#f9f3ef1c", "#fbfdff72"] as const
        : c1 === "gold" ? ["#ffdfb63b", "#aea3fa20"] as const
        : c1 === "U" ? ["#63639a1e", "#e1ddff65"] as const
        : null;
      layers.push({
        kind: "image",
        asset: `retro/reprint/${c1}.webp`,
        fallback: { asset: base, rect: narrow ? [0, -11, 1062, 1500] : [14, 10, 1034, 1454] },
        ...(tint ? { tints: [
          { fill: tint[0], rect: [60, 60, 942, 1356] },
          { fill: tint[1], rect: [112, 888, 838, 427] },
        ] as const } : {}),
      });
    }
  } else if (style === "modern_2003" || style === "future_sight" || style === "textless") {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      if (style === "modern_2003") {
        layers.push({ kind: "image", asset: "modern_2003/base/gold.webp" });
      } else {
        layers.push({
          kind: "dual_split",
          leftAsset: `${style}/base/${c1}.webp`,
          rightAsset: `${style}/base/${c2}.webp`,
          featherMask: "masks/right-half-feather.png",
        });
      }
    } else {
      layers.push({ kind: "image", asset: `${style}/base/${c1}.webp` });
    }
  } else if (family) {
    addShowcaseLayers(layers, family, primaryColor, secondaryColor, dualMode,
      isLegendary, resolveEffectiveSecurityStamp(input, true) !== "none", hasPtBox);
  } else if (style === "showcase") {
    const c1 = mapAssetColor(primaryColor, true, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, true, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `showcase/base/${c1}.webp`,
        rightAsset: `showcase/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `showcase/base/${c1}.webp` });
    }
  } else if (style === "borderless" || style === "extended" || style === "full_art") {
    const folder = `${style}/base`;
    const c1 = mapAssetColor(primaryColor, true, false);
    if (style === "extended" && coloredArtifact) {
      // The extended artifact plate is translucent. Keep the metallic
      // shoulders outside the colored title and rules paper.
      layers.push({
        kind: "image", asset: "modern/base/artifact.webp",
        regions: [[36, 910, 990, 447]],
      });
      layers.push({
        kind: "image", asset: `extended/base/${c1}.webp`,
        regions: [[65, 58, 932, 101], [75, 923, 912, 445]],
      });
      layers.push({ kind: "image", asset: "extended/base/artifact.webp" });
      layers.push({ kind: "image", asset: `extended/base/${c1}.webp`, regionMask: "masks/pinline.png" });
    } else if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, true, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `${folder}/${c1}.webp`,
        rightAsset: `${folder}/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `${folder}/${c1}.webp` });
    }
  } else if (isDevoid) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `devoid/base/${c1}.webp`,
        rightAsset: `devoid/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `devoid/base/${c1}.webp` });
    }
  } else if (isSnow) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (dualMode === "dual_gold" && secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({ kind: "image", asset: "snow/base/gold.webp" });
      layers.push({
        kind: "dual_split",
        leftAsset: `snow/base/${c1}.webp`,
        rightAsset: `snow/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/pinline.png",
      });
      layers.push({
        kind: "dual_split",
        leftAsset: `snow/base/${c1}.webp`,
        rightAsset: `snow/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/textbox.png",
        opacity: 0.72,
      });
    } else if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `snow/base/${c1}.webp`,
        rightAsset: `snow/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `snow/base/${c1}.webp` });
    }
  } else if (isUniversesBeyond) {
    const c1 = mapAssetColor(primaryColor, false, false);
    if (dualMode === "dual_gold" && secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({ kind: "image", asset: "ub/base/gold.webp" });
      layers.push({
        kind: "dual_split",
        leftAsset: `ub/base/${c1}.webp`,
        rightAsset: `ub/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/pinline.png",
      });
      layers.push({
        kind: "dual_split",
        leftAsset: `ub/base/${c1}.webp`,
        rightAsset: `ub/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/textbox.png",
        opacity: 0.72,
      });
    } else if (secondaryColor) {
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `ub/base/${c1}.webp`,
        rightAsset: `ub/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `ub/base/${c1}.webp` });
    }
  } else {
    // Standard Modern M15 with true MTG dual-color gold, hybrid, and dual-land compositing
    if (dualMode === "dual_gold" && secondaryColor) {
      const c1 = mapAssetColor(primaryColor, false, false);
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({ kind: "image", asset: "modern/base/gold.webp" });
      layers.push({
        kind: "dual_split",
        leftAsset: `modern/base/${c1}.webp`,
        rightAsset: `modern/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/pinline.png",
      });
      // Authentic M15 dual-gold cards also carry a subtle left-to-right dual-color
      // parchment tint across the rules text box while keeping the gold outer frame & bars.
      layers.push({
        kind: "dual_split",
        leftAsset: `modern/base/${c1}.webp`,
        rightAsset: `modern/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/textbox.png",
        opacity: 0.78,
      });
    } else if (dualMode === "dual_hybrid" && secondaryColor) {
      const c1 = mapAssetColor(primaryColor, false, false);
      const c2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `modern/base/${c1}.webp`,
        rightAsset: `modern/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
      // Authentic MTG hybrid cards keep neutral off-white/silver title and type bars
      // instead of bleeding saturated left/right colors across the header bars.
      layers.push({
        kind: "image",
        asset: "modern/base/W.webp",
        regionMask: "masks/title-type-bars.png",
        opacity: 0.88,
      });
    } else if (dualMode === "dual_land") {
      const c1 = mapAssetColor(primaryColor, true, false);
      const c2 = secondaryColor ? mapAssetColor(secondaryColor, true, false) : c1;
      layers.push({ kind: "image", asset: "modern/base/land.webp" });
      layers.push({
        kind: "dual_split",
        leftAsset: `modern/base/${c1}.webp`,
        rightAsset: `modern/base/${c2}.webp`,
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/pinline.png",
      });
      // Authentic dual lands tint the rules box in their two mana colors
      // while keeping the sandstone outer frame and neutral title/type bars.
      const LAND_BOX_TINTS: Record<string, string> = {
        W: "#efe7d2",
        U: "#7fb4dc",
        B: "#9b93a2",
        R: "#eb8968",
        G: "#8ec198",
      };
      layers.push({
        kind: "dual_tint",
        leftColor: LAND_BOX_TINTS[c1] ?? "#d8cfc2",
        rightColor: LAND_BOX_TINTS[c2] ?? "#d8cfc2",
        featherMask: "masks/right-half-feather.png",
        regionMask: "masks/textbox.png",
        opacity: 0.62,
      });
      if (input.layout === "modal_dfc" && input.faceIndex === 1 && !secondaryColor) {
        darkReverseBars = true;
        const backColors: Record<string, string> = {
          W: "#806839", U: "#205881", B: "#352f37", R: "#993819", G: "#255335",
        };
        const ink = backColors[c1] ?? "#46352e";
        layers.push({
          kind: "dual_tint", leftColor: ink, rightColor: ink,
          featherMask: "masks/right-half-feather.png",
          regionMask: "masks/title-type-bars.png", opacity: 0.94,
        });
      }
    } else {
      const c1 = mapAssetColor(primaryColor, true, true);
      if (c1 === "land" && (input.frameAccent ?? "auto") === "auto" &&
          /\badd\b[^\n.]*\b(?:any (?:one )?color|any combination of colors)\b/i.test(oracleText)) {
        layers.push({ kind: "image", asset: "modern/base/land.webp" });
        layers.push({ kind: "image", asset: "modern/base/gold.webp", regionMask: "masks/pinline-and-bars.png" });
        layers.push({ kind: "image", asset: "modern/base/gold.webp", regionMask: "masks/textbox.png", opacity: 0.65 });
      } else if (coloredArtifact) {
        layers.push({ kind: "image", asset: "modern/base/artifact.webp" });
        layers.push({ kind: "image", asset: `modern/base/${c1}.webp`, regionMask: "masks/pinline.png" });
      } else {
        layers.push({ kind: "image", asset: `modern/base/${c1}.webp` });
        if (c1 === "artifact") {
          layers.push({
            kind: "dual_tint", leftColor: "#d5e5f5", rightColor: "#edf3fb",
            featherMask: "masks/right-half-feather.png",
            regionMask: "masks/title-type-bars.png", opacity: 0.55,
          }, {
            kind: "dual_tint", leftColor: "#e3effc", rightColor: "#eff7ff",
            featherMask: "masks/right-half-feather.png",
            regionMask: "masks/textbox.png", opacity: 0.46,
          });
        }
      }
    }
  }

  // These layouts share a single illustration. Recolor only the second
  // panel, retaining the original primary title, illustration and type line.
  if (input.secondaryFace && otherAccent !== "auto" && !isBattle) {
    const color = mapAssetColor(otherAccent, false, false);
    if (layout === "flip") {
      layers.push({ kind: "image", asset: `flip/base/${color}.webp`, regions: [[0, 741, 1062, 741]] });
    } else if (layout === "adventure" || layout === "omen") {
      layers.push({
        kind: "image",
        asset: layout === "adventure" ? adventurePlate(color) : `omen/base/${color}.webp`,
        regions: [[69, 922, 462, 447]],
      });
    }
  }

  const isSpecialtyMultiplayer =
    layout === "plane" ||
    layout === "phenomenon" ||
    layout === "dungeon" ||
    layout === "scheme" ||
    layout === "conspiracy" ||
    layout === "meld";

  // Nyx Enchantment starfield overlay (modern style non-saga/non-split/non-planeswalker/non-battle)
  const supportsNyxOverlay = isEnchantment && layout !== "saga" && supportsNyxFrame(input);
  if (supportsNyxOverlay) {
    if (secondaryColor) {
      layers.push({
        kind: "dual_split",
        leftAsset: `nyx/sides/${mapNyxColor(primaryColor)}.webp`,
        rightAsset: `nyx/sides/${mapNyxColor(secondaryColor)}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `nyx/sides/${mapNyxColor(primaryColor)}.webp` });
    }
  }

  // Miracle glowing top-filigree overlay
  const supportsMiracle =
    isMiracle &&
    !isBattle &&
    !isTokenFrame &&
    !isEmblemFrame &&
    !isSpecialtyMultiplayer &&
    style !== "retro" &&
    style !== "future_sight" &&
    style !== "textless" &&
    layout !== "split" &&
    layout !== "room" &&
    layout !== "aftermath" &&
    layout !== "flip";
  if (supportsMiracle) {
    const mc1 = mapAssetColor(primaryColor, false, false);
    if (secondaryColor) {
      const mc2 = mapAssetColor(secondaryColor, false, false);
      layers.push({
        kind: "dual_split",
        leftAsset: `miracle/${mc1}.webp`,
        rightAsset: `miracle/${mc2}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      layers.push({ kind: "image", asset: `miracle/${mc1}.webp` });
    }
  }

  // Companion Crown OR Legendary Crown overlay + authentic black top-shoulder notch cutout
  const supportsCrown =
    (isCompanion || isLegendary) &&
    !isBattle &&
    !isTokenFrame &&
    !isEmblemFrame &&
    !isSpecialtyMultiplayer &&
    style !== "retro" &&
    style !== "modern_2003" &&
    style !== "future_sight" &&
    style !== "textless" &&
    style !== "showcase" &&
    layout !== "planeswalker" &&
    layout !== "split" &&
    layout !== "room" &&
    layout !== "aftermath" &&
    layout !== "flip";
  if (supportsCrown) {
    if (borderColor === "black" && style !== "borderless") {
      layers.push({ kind: "image", asset: "borders/legendary-notch.webp" });
    }
    if (isCompanion) {
      const cc1 = mapAssetColor(primaryColor, false, false);
      if (secondaryColor) {
        const cc2 = mapAssetColor(secondaryColor, false, false);
        layers.push({
          kind: "dual_split",
          leftAsset: `crowns/companion/${cc1}.webp`,
          rightAsset: `crowns/companion/${cc2}.webp`,
          featherMask: "masks/right-half-feather.png",
        });
      } else {
        layers.push({ kind: "image", asset: `crowns/companion/${cc1}.webp` });
      }
    } else if (isUniversesBeyond) {
      const uc1 = mapAssetColor(primaryColor, false, false);
      if (secondaryColor) {
        const uc2 = mapAssetColor(secondaryColor, false, false);
        layers.push({
          kind: "dual_split",
          leftAsset: `crowns/ub/${uc1}.webp`,
          rightAsset: `crowns/ub/${uc2}.webp`,
          featherMask: "masks/right-half-feather.png",
        });
      } else {
        layers.push({ kind: "image", asset: `crowns/ub/${uc1}.webp` });
      }
    } else {
      const crownFolder = isEnchantment ? "crowns/nyx" : "crowns/standard";
      if (secondaryColor) {
        layers.push({
          kind: "dual_split",
          leftAsset: `${crownFolder}/${mapCrownColor(primaryColor, isEnchantment)}.webp`,
          rightAsset: `${crownFolder}/${mapCrownColor(secondaryColor, isEnchantment)}.webp`,
          featherMask: "masks/right-half-feather.png",
        });
      } else {
        layers.push({
          kind: "image",
          asset: `${crownFolder}/${mapCrownColor(primaryColor, isEnchantment)}.webp`,
        });
      }
    }
  }

  // Authentic Brothers' War Prototype raster inset band + curved mana capsule + protruding 3D P/T plaque
  if (layout === "prototype" && style !== "retro" && style !== "textless") {
    const protoLineMatch = /^Prototype\s+((?:\{[^}]+\})+)/im.exec(oracleText);
    const protoCost = (input.face.prototypeManaCost?.trim() || protoLineMatch?.[1] || "").toUpperCase();
    const protoColors = new Set<string>();
    for (const c of ["W", "U", "B", "R", "G"]) {
      if (protoCost.includes(`{${c}`) || protoCost.includes(`/${c}`)) {
        protoColors.add(c);
      }
    }
    const protoColor =
      protoColors.size > 1 ? "gold" : protoColors.size === 1 ? Array.from(protoColors)[0]! : "B";
    layers.push({ kind: "image", asset: `prototype/band/${protoColor}.webp` });
  }

  // Border color override (white, silver, gold)
  if (
    borderColor !== "black" &&
    style !== "borderless" &&
    layout !== "split" &&
    layout !== "room" &&
    layout !== "aftermath" &&
    layout !== "flip" &&
    layout !== "station" &&
    !isBattle
  ) {
    layers.push({ kind: "image", asset: `borders/${borderColor}.webp` });
  }

  const geometry = buildGeometry(layout, style, borderColor, primaryColor, dualMode, {
    isThreeAbilityPw,
    isFullArtBasic,
    isBattle,
  });

  if (family) alignShowcase(geometry, family);
  if (darkReverseBars) {
    geometry.titleInk = geometry.typeInk = "#fff9ed";
    geometry.hasHeaderShadow = true;
  }
  const firstLayer = layers[0];
  if (firstLayer?.kind === "image" && firstLayer.asset === "modern/base/colorless.webp") {
    geometry.colorlessUnderlay = true;
    geometry.illustrationRect = geometry.artRect;
    geometry.artRect = [42, 42, 978, 1332];
    geometry.artClipRadius = 20;
  }

  // Composite authentic 3D beveled ivory-gold Saga chapter medallions (saga/chapters/{1..6|blank}.webp)
  // using the exact same proportional chapter layout solver as renderCompositedSagaText.
  if (layout === "saga") {
    const sagaPlan = computeSagaChapterLayout(input.face.oracleText, geometry.rulesRect);
    for (const row of sagaPlan.rows) {
      for (const badge of row.badges) {
        const width = Math.round(badge.height * 72 / 82);
        layers.push({
          kind: "image",
          asset: badge.asset,
          rect: [Math.round(row.hexCx - width / 2), Math.round(badge.cy - badge.height / 2), width, badge.height],
        });
      }
    }
  }

  const watermarkId = normalizeWatermarkId(input.watermark);
  if (watermarkId) {
    // Two legacy watermark files duplicate guild emblems. Render the
    // generic creator symbols independently of those private bitmaps.
    const mark = watermarkId === "flame" || watermarkId === "sphere"
      ? `builtin:${watermarkId}`
      : `watermarks/${watermarkId}.webp`;
    if ((layout === "split" || layout === "room") && input.secondaryFace) {
      const leftId = resolveColorIdentity(input.face, input.frameAccent ?? "auto");
      const rightId = resolveColorIdentity(input.secondaryFace, otherAccent);
      const isRoom = layout === "room";
      const wmSize = isRoom ? 210 : isFuseSplit ? 215 : 268;
      // Landscape rules box centers rotated -90deg CCW onto portrait 1062x1482:
      // portrait (x, y) = (landscapeY, CARD_HEIGHT - landscapeX)
      const rulesCy = isRoom ? 878 : isFuseSplit ? 768 : 828;
      const leftCx = rulesCy;
      const leftCy = CARD_HEIGHT - (isRoom ? 432 : 422);
      const rightCx = rulesCy;
      const rightCy = CARD_HEIGHT - (isRoom ? 1111 : 1106);
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [Math.round(leftCx - wmSize / 2), Math.round(leftCy - wmSize / 2), wmSize, wmSize],
        tintLeft: WATERMARK_TINTS[leftId.primaryColor],
        opacity: 0.36,
        rotationDeg: -90,
      });
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [Math.round(rightCx - wmSize / 2), Math.round(rightCy - wmSize / 2), wmSize, wmSize],
        tintLeft: WATERMARK_TINTS[rightId.primaryColor],
        opacity: 0.36,
        rotationDeg: -90,
      });
    } else if (layout === "aftermath" && input.secondaryFace) {
      const topId = resolveColorIdentity(input.face, input.frameAccent ?? "auto");
      const botId = resolveColorIdentity(input.secondaryFace, otherAccent);
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [466, 610, 130, 130],
        tintLeft: WATERMARK_TINTS[topId.primaryColor],
        opacity: 0.34,
      });
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [164, 974, 230, 230],
        tintLeft: WATERMARK_TINTS[botId.primaryColor],
        opacity: 0.34,
        rotationDeg: 90,
      });
    } else if (layout === "flip") {
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [456, 162, 150, 150],
        tintLeft: WATERMARK_TINTS[primaryColor],
        opacity: 0.32,
      });
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [456, 1054, 150, 150],
        tintLeft: WATERMARK_TINTS[otherAccent === "auto" ? primaryColor : otherAccent],
        opacity: 0.32,
        rotationDeg: 180,
      });
    } else if (layout !== "split" && layout !== "room") {
      const [rx, ry, rw, rh] = geometry.rulesRect;
      const wmSize = Math.round(Math.min(rw * 0.72, rh * 0.80, 344));
      const wmX = Math.round(rx + (rw - wmSize) / 2);
      const wmY = Math.round(ry + (rh - wmSize) / 2);
      const tintLeft = WATERMARK_TINTS[primaryColor];
      const tintRight = secondaryColor ? WATERMARK_TINTS[secondaryColor] : undefined;
      layers.push({
        kind: "watermark",
        asset: mark,
        rect: [wmX, wmY, wmSize, wmSize],
        tintLeft,
        ...(tintRight ? { tintRight } : {}),
        opacity: tintRight ? 0.44 : 0.34,
      });
    }
  }

  // Rare/Mythic color-matched holo-stamp pinline arch cradle.
  // Planeswalker, Adventure, Leveler, Aftermath, and Station masters already include baked/custom lower edges.
  const isRareOrMythic = input.rarity === "rare" || input.rarity === "mythic";
  const stampOverride = input.securityStamp ?? "auto";
  const usesOvalHoloArch =
    stampOverride === "oval" || (stampOverride === "auto" && isRareOrMythic && !isUniversesBeyond);
  if (
    !family &&
    usesOvalHoloArch &&
    geometry.showHoloStamp &&
    borderColor === "black" &&
    !isBattle &&
    !isTokenFrame &&
    !isEmblemFrame &&
    !isSpecialtyMultiplayer &&
    !isFullArtBasic &&
    !isDevoid &&
    !isUniversesBeyond &&
    layout !== "split" &&
    layout !== "room" &&
    layout !== "aftermath" &&
    layout !== "flip" &&
    layout !== "leveler" &&
    layout !== "station" &&
    layout !== "saga" &&
    layout !== "class" &&
    layout !== "case" &&
    layout !== "planeswalker" &&
    layout !== "adventure" &&
    layout !== "omen" &&
    style !== "borderless" &&
    style !== "retro" &&
    style !== "modern_2003" &&
    style !== "future_sight" &&
    style !== "textless"
  ) {
    if (
      secondaryColor &&
      (dualMode === "dual_gold" || dualMode === "dual_hybrid" || dualMode === "dual_land")
    ) {
      const archLeft = mapAssetColor(primaryColor, true, true);
      const archRight = mapAssetColor(secondaryColor, true, true);
      layers.push({
        kind: "dual_split",
        leftAsset: `holo-arch/${archLeft}.webp`,
        rightAsset: `holo-arch/${archRight}.webp`,
        featherMask: "masks/right-half-feather.png",
      });
    } else {
      const archKey = mapAssetColor(primaryColor, true, true);
      layers.push({ kind: "image", asset: `holo-arch/${archKey}.webp` });
    }
  }

  // Flip cards get upright top-right PT pill AND 180deg-rotated bottom-left PT pill.
  if (layout === "flip") {
    const ptKey = mapPtColor(primaryColor, dualMode, false);
    if (hasPtBox) {
      layers.push({
        kind: "image",
        asset: `pt/${ptKey}.webp`,
        rect: [793, 336, 214, 106],
      });
    }
    const secHasPt = Boolean(
      input.secondaryFace?.power?.trim() || input.secondaryFace?.toughness?.trim(),
    );
    if (secHasPt) {
      layers.push({
        kind: "image",
        asset: `pt/${otherAccent === "auto" ? ptKey : otherAccent}.webp`,
        rect: [55, 926, 214, 106],
        rotationDeg: 180,
      });
    }
  }

  // Power / Toughness stat box (all 10 masters including pt/vehicle.webp share unified 214x106 geometry).
  // Borderless, Leveler, Flip, Aftermath, and Station handle their own PT boxes.
  if (
    hasPtBox &&
    !family &&
    !geometry.isRetroTypography &&
    style !== "borderless" &&
    !isBattle &&
    !isEmblemFrame &&
    (!isSpecialtyMultiplayer || layout === "meld") &&
    layout !== "planeswalker" &&
    layout !== "split" &&
    layout !== "room" &&
    layout !== "aftermath" &&
    layout !== "flip" &&
    layout !== "leveler" &&
    layout !== "station"
  ) {
    const ptKey = isDevoid ? "colorless" : mapPtColor(primaryColor, dualMode, isVehicle);
    layers.push({
      kind: "image",
      asset: `pt/${ptKey}.webp`,
      rect: geometry.ptRect,
    });
  }

  const cacheKey = JSON.stringify({
    v: 14,
    isThreeAbilityPw,
    layout,
    style,
    borderColor,
    watermark: watermarkId,
    layers,
  });

  return {
    cacheKey,
    style,
    layout,
    borderColor,
    primaryColor,
    secondaryColor,
    dualMode,
    isLegendary,
    isEnchantment,
    isVehicle,
    hasPtBox,
    layers,
    geometry,
  };
}
