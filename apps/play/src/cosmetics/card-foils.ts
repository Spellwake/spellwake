import inspectionLayouts from "../data/inspection-layouts.json";
import type {
  CardBorderColor,
  FoilFinishId,
  NeonInkColor,
  OriginalFoilFrame,
  PatternFoilKind,
} from "@spellwake/booster-pack";
import { resolveMtgjsonCardFinish } from "@spellwake/sealed-products";
import { scryfallImage } from "../data/scryfall-images";

export type {
  CardBorderColor,
  FoilFinishId,
  NeonInkColor,
  PatternFoilKind,
};

/**
 * The 18 Spellwake v3 WebGL2 card foil treatments covering every official MTG
 * finish & promoType from Alpha through 2026:
 * 0: Nonfoil, 1: Traditional, 2: Etched, 3: Galaxy, 4: Surge,
 * 5: Fractured, 6: Halo, 7: Gilded, 8: Neon Ink, 9: Pattern Foil,
 * 10: Double Rainbow (Serialized), 11: Confetti, 12: Oil Slick Raised,
 * 13: Textured, 14: Raised Foil, 15: Ripple, 16: First-Place Gold,
 * 17: Silver Scroll / Silver Foil.
 */
export type FoilFinishSpec = {
  id: FoilFinishId;
  shaderIndex:
    | 0
    | 1
    | 2
    | 3
    | 4
    | 5
    | 6
    | 7
    | 8
    | 9
    | 10
    | 11
    | 12
    | 13
    | 14
    | 15
    | 16
    | 17;
  label: string;
  shortLabel: string;
  subtitle: string;
  hasGlints: boolean;
  badgeColor: string;
};

export const FOIL_FINISH_SPECS: Readonly<Record<FoilFinishId, FoilFinishSpec>> =
  {
    nonfoil: {
      id: "nonfoil",
      shaderIndex: 0,
      label: "Nonfoil",
      shortLabel: "Nonfoil",
      subtitle: "Satin Cardstock Baseline",
      hasGlints: false,
      badgeColor: "#b8b0a0",
    },
    traditional: {
      id: "traditional",
      shaderIndex: 1,
      label: "Traditional Foil",
      shortLabel: "Foil",
      subtitle: "Classic Prismatic Micro-Grating",
      hasGlints: true,
      badgeColor: "#8ed8f8",
    },
    etched: {
      id: "etched",
      shaderIndex: 2,
      label: "Etched Foil",
      shortLabel: "Etched",
      subtitle: "Burnished Bronze & Sandblast Grit",
      hasGlints: true,
      badgeColor: "#d9a96a",
    },
    galaxy: {
      id: "galaxy",
      shaderIndex: 3,
      label: "Galaxy Foil",
      shortLabel: "Galaxy",
      subtitle: "Cosmic Starfield & Nebula Bokeh",
      hasGlints: true,
      badgeColor: "#a89cf8",
    },
    surge: {
      id: "surge",
      shaderIndex: 4,
      label: "Surge Foil",
      shortLabel: "Surge",
      subtitle: "Sweeping Liquid-Chrome S-Waves",
      hasGlints: true,
      badgeColor: "#9ee8f5",
    },
    fractured: {
      id: "fractured",
      shaderIndex: 5,
      label: "Fractured Foil",
      shortLabel: "Fractured",
      subtitle: "Dichroic Cut-Crystal Shards",
      hasGlints: true,
      badgeColor: "#e6b8ff",
    },
    halo: {
      id: "halo",
      shaderIndex: 6,
      label: "Halo Foil",
      shortLabel: "Halo",
      subtitle: "Concentric Rings & Liquid Oil",
      hasGlints: true,
      badgeColor: "#5ce0b8",
    },
    gilded: {
      id: "gilded",
      shaderIndex: 7,
      label: "Gilded Foil",
      shortLabel: "Gilded",
      subtitle: "24k Embossed Gold & Fine Guilloche",
      hasGlints: true,
      badgeColor: "#f2c65a",
    },
    neon_ink: {
      id: "neon_ink",
      shaderIndex: 8,
      label: "Neon Ink Foil",
      shortLabel: "Neon Ink",
      subtitle: "Fluorescent Ink on Matte Obsidian",
      hasGlints: true,
      badgeColor: "#ff5ac8",
    },
    pattern_foil: {
      id: "pattern_foil",
      shaderIndex: 9,
      label: "Pattern Foil",
      shortLabel: "Pattern",
      subtitle: "Embossed Symbol & Scale Lattice",
      hasGlints: true,
      badgeColor: "#6fe2ff",
    },
    double_rainbow: {
      id: "double_rainbow",
      shaderIndex: 10,
      label: "Double Rainbow Foil",
      shortLabel: "Serialized",
      subtitle: "Counter-Sweep Airy Prism & Serial Plaque",
      hasGlints: true,
      badgeColor: "#ffd66b",
    },
    confetti: {
      id: "confetti",
      shaderIndex: 11,
      label: "Confetti Foil",
      shortLabel: "Confetti",
      subtitle: "Parallax Holographic Confetti",
      hasGlints: true,
      badgeColor: "#f472b6",
    },
    oil_slick: {
      id: "oil_slick",
      shaderIndex: 12,
      label: "Oil Slick Raised Foil",
      shortLabel: "Oil Slick",
      subtitle: "Obsidian Petrol Lacquer & Raised Ink",
      hasGlints: true,
      badgeColor: "#34d399",
    },
    textured: {
      id: "textured",
      shaderIndex: 13,
      label: "Textured Foil",
      shortLabel: "Textured",
      subtitle: "Sculpted Topographical Contour Grooves",
      hasGlints: true,
      badgeColor: "#60a5fa",
    },
    raised_foil: {
      id: "raised_foil",
      shaderIndex: 14,
      label: "Raised Foil",
      shortLabel: "Raised",
      subtitle: "Matte Velvet Art & 3D Raised 24k Gold",
      hasGlints: true,
      badgeColor: "#fbbf24",
    },
    ripple: {
      id: "ripple",
      shaderIndex: 15,
      label: "Ripple Foil",
      shortLabel: "Ripple",
      subtitle: "Multi-Center Liquid Water Ripples",
      hasGlints: true,
      badgeColor: "#38bdf8",
    },
    first_place: {
      id: "first_place",
      shaderIndex: 16,
      label: "First-Place Gold Foil",
      shortLabel: "First-Place",
      subtitle: "Mirror-Polished 24k Trophy Gold",
      hasGlints: true,
      badgeColor: "#facc15",
    },
    silver_scroll: {
      id: "silver_scroll",
      shaderIndex: 17,
      label: "Silver Scroll Foil",
      shortLabel: "Silver",
      subtitle: "Brushed Sterling Silver & Moonlight",
      hasGlints: true,
      badgeColor: "#cbd5e1",
    },
  };

export const FOIL_ONLY_FINISHES: readonly Exclude<FoilFinishId, "nonfoil">[] = [
  "traditional",
  "etched",
  "galaxy",
  "surge",
  "fractured",
  "halo",
  "gilded",
  "neon_ink",
  "pattern_foil",
  "double_rainbow",
  "confetti",
  "oil_slick",
  "textured",
  "raised_foil",
  "ripple",
  "first_place",
  "silver_scroll",
];

// Original booster foils from Urza's Legacy through Scourge. Modern retro
// reprints can share the artwork and border but have different foil plates.
const ORIGINAL_FOIL_SETS = new Set([
  "ulg", "uds", "mmq", "nem", "pcy", "inv", "pls", "7ed", "apc",
  "ody", "tor", "jud", "ons", "lgn", "scg",
]);

export function originalFoilFrame(
  finish: FoilFinishId,
  setCode?: string | null,
  layout?: string | null,
  collectorNumber?: string | null,
): OriginalFoilFrame {
  if (finish !== "traditional" || !setCode) return null;
  const code = setCode.trim().toLowerCase();
  if (!ORIGINAL_FOIL_SETS.has(code)) return null;
  // Invasion and Apocalypse include split cards without the portrait windows.
  if (!layout && (code === "inv" || code === "apc")) return null;
  if (layout && layout.toLowerCase() !== "normal") return null;
  // Dagger variants include a modern-frame Odyssey test print. Seventh
  // Edition and star-numbered alternates have dedicated foil scans.
  if (collectorNumber?.endsWith("\u2020")) return null;
  return code === "7ed" || collectorNumber?.endsWith("\u2605")
    ? "printed-star"
    : "add-star";
}

export const ORIGINAL_FRAME_FOIL = "Original Frame Foil";

export type ParsedCardTreatment = {
  originalFrame?: OriginalFoilFrame;
  finish: FoilFinishId;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  serialNumber?: string | null;
};

/**
 * Resolve any combination of Scryfall/MTGJSON finish label, promoTypes tags
 * (all 39 foil/treatment tags in MTGJSON v5.3.0), and serialNumber into exact
 * WebGL2 shader parameters.
 */
export function parseCardTreatment(
  finish: string | null | undefined,
  promoTypes?: readonly string[] | null,
  serialNumber?: string | null,
): ParsedCardTreatment {
  const normFinish = finish?.trim().toLowerCase() ?? "";
  const cleanSerial = serialNumber?.trim() || null;
  if (cleanSerial) {
    return { finish: "double_rainbow", serialNumber: cleanSerial };
  }
  if (normFinish === ORIGINAL_FRAME_FOIL.toLowerCase()) {
    return { finish: "traditional", originalFrame: "custom-star" };
  }
  const explicitNonfoil =
    normFinish === "nonfoil" || normFinish === "non-foil";
  const resolved = resolveMtgjsonCardFinish({
    ...(!explicitNonfoil && normFinish ? { sheetKey: normFinish } : {}),
    ...(normFinish ? { finishes: [normFinish] } : {}),
    ...(promoTypes ? { promoTypes } : {}),
  });
  return {
    finish: resolved.finishKind,
    ...(resolved.neonColor ? { neonColor: resolved.neonColor } : {}),
    ...(resolved.patternKind ? { patternKind: resolved.patternKind } : {}),
  };
}

/** Map any API, Scryfall, or display finish label to one of the 18 foil shaders. */
export function parseFoilFinish(
  finish: string | null | undefined,
  promoTypes?: readonly string[] | null,
  serialNumber?: string | null,
): FoilFinishId {
  return parseCardTreatment(finish, promoTypes, serialNumber).finish;
}

export function isFoilFinish(
  finish: string | null | undefined,
  promoTypes?: readonly string[] | null,
  serialNumber?: string | null,
): boolean {
  return parseFoilFinish(finish, promoTypes, serialNumber) !== "nonfoil";
}

/** Normalize an arbitrary Scryfall/Postgres border_color string into CardBorderColor. */
export function parseBorderColor(
  value: string | null | undefined,
): CardBorderColor | null {
  const norm = value?.trim().toLowerCase();
  if (
    norm === "black" ||
    norm === "white" ||
    norm === "silver" ||
    norm === "gold" ||
    norm === "borderless"
  ) {
    return norm;
  }
  return null;
}

export type PrintingTreatmentInput = {
  finish: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  frameEffects?: readonly string[] | null | undefined;
  borderColor?: string | null | undefined;
  fullArt?: boolean | null | undefined;
};

/**
 * Returns individual collector-meaningful treatment tags for a printing
 * (art/frame treatment, promo stamp, and foil finish), omitting plain
 * Nonfoil and mechanical frame effects.
 */
export function formatPrintingTreatmentTags(
  options: PrintingTreatmentInput,
): string[] {
  const normFinish = options.finish?.trim().toLowerCase() || "nonfoil";
  const promos = new Set(
    (options.promoTypes ?? []).map((p) => p.trim().toLowerCase()),
  );
  const effects = new Set(
    (options.frameEffects ?? []).map((e) => e.trim().toLowerCase()),
  );

  const tags: string[] = [];

  // 1. Art & frame treatments
  if (effects.has("extendedart")) tags.push("Extended Art");
  else if (options.borderColor?.trim().toLowerCase() === "borderless")
    tags.push("Borderless");
  else if (promos.has("japanshowcase")) tags.push("Japan Showcase");
  else if (effects.has("showcase")) tags.push("Showcase");
  else if (promos.has("poster")) tags.push("Poster");
  else if (options.fullArt || effects.has("fullart")) tags.push("Full Art");
  else if (effects.has("shatteredglass")) tags.push("Shattered Glass");
  else if (effects.has("colorshifted")) tags.push("Colorshifted");

  // 2. Promo & edition stamps
  if (promos.has("serialized")) tags.push("Serialized");
  if (promos.has("prerelease")) tags.push("Prerelease");
  else if (promos.has("promopack")) tags.push("Promo Pack");
  else if (promos.has("buyabox")) tags.push("Buy-a-Box");
  else if (promos.has("boxtopper")) tags.push("Box Topper");
  else if (promos.has("judgegift")) tags.push("Judge Gift");
  else if (promos.has("fnm")) tags.push("FNM");

  // 3. Foil / finish (plain Nonfoil is implicit)
  if (normFinish !== "nonfoil" && normFinish !== "non-foil") {
    if (promos.has("manafoil")) {
      tags.push("Mana Foil");
    } else if (promos.has("stepandcompleat")) {
      tags.push("Step-and-Compleat Foil");
    } else {
      const parsed = parseCardTreatment(normFinish, options.promoTypes);
      tags.push(
        parsed.finish === "traditional"
          ? "Foil"
          : FOIL_FINISH_SPECS[parsed.finish].label,
      );
    }
  }

  return tags;
}

/**
 * Splits a formatted treatment label (e.g. "Full Art · Foil", "Extended Art · Nonfoil")
 * into individual non-empty treatment tags, omitting plain "Nonfoil".
 */
export function parseTreatmentTags(label: string | null | undefined): string[] {
  const visible = visibleFinishLabel(label);
  if (!visible) return [];
  return visible
    .split("·")
    .map((part) => part.trim())
    .filter(Boolean);
}

/**
 * Canonical human-readable printing treatment label shared across Collection Cards,
 * Market Listings/Buy Orders, Predictions, Pack Opening, Decks, and Cubes.
 * Examples: "Borderless · Galaxy Foil", "Extended Art · Surge Foil", "Mana Foil",
 * "Prerelease · Foil", "Extended Art · Nonfoil", "Nonfoil".
 */
export function formatPrintingTreatment(
  options: PrintingTreatmentInput,
): string {
  const normFinish = options.finish?.trim().toLowerCase() || "nonfoil";
  const tags = formatPrintingTreatmentTags(options);
  if (normFinish === "nonfoil" || normFinish === "non-foil") {
    return tags.length > 0 ? [...tags, "Nonfoil"].join(" · ") : "Nonfoil";
  }
  return tags.length > 0 ? tags.join(" · ") : "Nonfoil";
}

/**
 * Returns the display label for a card finish when it is a foil or special
 * treatment, or `null` for plain Nonfoil (the default, left implicit in UI).
 * Strips redundant `"Nonfoil"` suffixes from compound treatments like
 * `"Extended Art · Nonfoil"` -> `"Extended Art"`.
 */
export function visibleFinishLabel(
  finish: string | null | undefined,
): string | null {
  const raw = finish?.trim() ?? "";
  if (!raw) return null;
  const parts = raw
    .split("·")
    .map((part) => part.trim())
    .filter((part) => part.length > 0 && !/^non[- ]?foil$/i.test(part));
  return parts.length > 0 ? parts.join(" · ") : null;
}

const DOUBLE_FACED_LAYOUTS = new Set([
  "transform",
  "transform-battle",
  "modal_dfc",
  "reversible_card",
  "double_faced_token",
  "art_series",
]);

/** Whether an MTG card layout has a distinct printed back face. */
export function isDoubleFacedLayout(layout: string | null | undefined): boolean {
  const norm = layout?.trim().toLowerCase() ?? "";
  return DOUBLE_FACED_LAYOUTS.has(norm);
}

/**
 * Resolve the back-face card image URL for a double-faced card, preferring an
 * explicit `backImageRef` when present and otherwise deriving the Scryfall back
 * scan from `externalPrintingRef` or a Scryfall front-face `imageUrl`.
 */
export function resolveBackFaceUrl(card: {
  backImageRef?: string | null | undefined;
  externalPrintingRef?: string | null | undefined;
  layout?: string | null | undefined;
  imageUrl?: string | null | undefined;
}): string | null {
  const explicit = card.backImageRef?.trim();
  if (explicit) return explicit;
  if (!isDoubleFacedLayout(card.layout)) return null;
  if (card.externalPrintingRef) {
    const derived = scryfallImage(card.externalPrintingRef, "normal", "back");
    if (derived) return derived;
  }
  const frontUrl = card.imageUrl?.trim();
  if (frontUrl && /cards\.scryfall\.io\/[^/]+\/front\//i.test(frontUrl)) {
    return frontUrl.replace(/(\/cards\.scryfall\.io\/[^/]+\/)front\//i, "$1back/");
  }
  return null;
}

/**
 * Split a double-faced card name (`"Front // Back"`) into face names.
 * Returns `{ front, back: null }` for single-faced names.
 */
export function splitFaceNames(name: string): {
  front: string;
  back: string | null;
} {
  const trimmed = name.trim();
  const sep = trimmed.indexOf(" // ");
  if (sep < 0) return { front: trimmed, back: null };
  const front = trimmed.slice(0, sep).trim() || trimmed;
  const back = trimmed.slice(sep + 4).trim() || null;
  return { front, back };
}

/** Scryfall groups Aftermath with split cards. Its second half reads in the opposite direction. */
// Compact Oracle name index for screens that have only a printed name and scan.
// Explicit layout and rules always take precedence over fallback catalogue data.
const knownLayouts: Readonly<Record<string, string>> = inspectionLayouts;
export function inspectionLayout(layout: string | null | undefined, rules?: string | null, name?: string) {
  const kind = layout?.trim().toLowerCase();
  const key = name?.trim().toLowerCase() ?? "";
  const known = Object.hasOwn(knownLayouts, key) ? knownLayouts[key] : undefined;
  if (kind === "transform" && known === "transform-battle") return known;
  if ((kind === "split" || !kind) && (/(?:^|\n|\/\/)\s*Aftermath\b/i.test(rules ?? "") ||
      (!rules && known === "aftermath"))) return "aftermath";
  return kind || known;
}

/** Planes, phenomena and Battles have one reading orientation per face. */
export function zoomRotationStep(
  layout: string | null | undefined,
  typeLine?: string | null,
  flipped = false,
): 90 | 180 | 270 | null {
  const kind = layout?.trim().toLowerCase();
  const face = typeLine?.split("//")[flipped ? 1 : 0]?.trim() ?? "";
  if (["planar", "plane", "phenomenon", "battle", "transform-battle"].includes(kind ?? "") || /\b(?:battle|plane|phenomenon)\b/i.test(face)) {
    return null;
  }
  return layoutRotationStep(layout, typeLine, flipped);
}

/** Return the natural inspection rotation angle supported for an MTG card layout. */
export function layoutRotationStep(
  layout: string | null | undefined,
  typeLine?: string | null,
  flipped = false,
): 90 | 180 | 270 | null {
  const norm = layout?.trim().toLowerCase() ?? "";
  if (norm === "flip") return 180;
  if (norm === "aftermath") return 270;
  if (
    norm === "planar" ||
    norm === "split" ||
    norm === "room"
  ) {
    return 90;
  }
  if (norm === "battle") {
    return flipped ? null : 90;
  }
  const rawType = typeLine?.trim() ?? "";
  if (!rawType) return null;
  const faceTypes = rawType.split("//").map((part) => part.trim().toLowerCase());
  const activeFaceType =
    faceTypes.length > 1
      ? (flipped ? faceTypes[1] : faceTypes[0]) ?? ""
      : flipped
        ? ""
        : faceTypes[0] ?? "";
  if (
    /\bbattle\b/.test(activeFaceType) ||
    /\broom\b/.test(activeFaceType) ||
    activeFaceType === "plane" ||
    activeFaceType.startsWith("plane —") ||
    activeFaceType.startsWith("plane -") ||
    activeFaceType === "phenomenon"
  ) {
    return 90;
  }
  return null;
}

/**
 * Return the automatic clockwise rotation (0° or 90°) for click-to-zoom card
 * inspection so cards printed sideways (Battles, Split cards, Rooms, Planechase
 * Planes & Phenomena) open immediately upright and readable.
 *
 * Flip cards (Kamigawa 180°) and Aftermath cards stay at 0°, and transforming
 * Battles return to 0° when flipped to their non-Battle back face.
 */
export function zoomAutoRotation(card: {
  layout?: string | null | undefined;
  typeLine?: string | null | undefined;
  flipped?: boolean | undefined;
}): 0 | 90 {
  const normLayout = card.layout?.trim().toLowerCase() ?? "";
  if (normLayout === "flip" || normLayout === "aftermath") return 0;
  if (
    normLayout === "planar" || normLayout === "plane" || normLayout === "phenomenon" ||
    normLayout === "split" ||
    normLayout === "room"
  ) {
    return 90;
  }
  if (normLayout === "battle" || normLayout === "transform-battle") {
    return card.flipped ? 0 : 90;
  }
  const rawType = card.typeLine?.trim() ?? "";
  if (!rawType) return 0;
  const faceTypes = rawType.split("//").map((part) => part.trim().toLowerCase());
  const activeFaceType =
    faceTypes.length > 1
      ? (card.flipped ? faceTypes[1] : faceTypes[0]) ?? ""
      : card.flipped
        ? ""
        : faceTypes[0] ?? "";
  if (
    /\bbattle\b/.test(activeFaceType) ||
    /\broom\b/.test(activeFaceType) ||
    activeFaceType === "plane" ||
    activeFaceType.startsWith("plane —") ||
    activeFaceType.startsWith("plane -") ||
    activeFaceType === "phenomenon"
  ) {
    return 90;
  }
  return 0;
}
