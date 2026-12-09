import type {
  CardBorderColor,
  FoilFinishId,
  NeonInkColor,
  PatternFoilKind,
} from "@spellwake/booster-pack";
import { resolveMtgjsonCardFinish } from "@spellwake/sealed-products";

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

export type ParsedCardTreatment = {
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

/**
 * Canonical human-readable printing treatment label shared across Collection Cards,
 * Market Listings/Buy Orders, Predictions, Pack Opening, Decks, and Cubes.
 * Examples: "Borderless · Galaxy Foil", "Extended Art · Surge Foil", "Mana Foil",
 * "Prerelease · Foil", "Extended Art · Nonfoil", "Nonfoil".
 */
export function formatPrintingTreatment(options: {
  finish: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  frameEffects?: readonly string[] | null | undefined;
  borderColor?: string | null | undefined;
  fullArt?: boolean | null | undefined;
}): string {
  const normFinish = options.finish?.trim().toLowerCase() || "nonfoil";
  const promos = new Set(
    (options.promoTypes ?? []).map((p) => p.trim().toLowerCase()),
  );
  const effects = new Set(
    (options.frameEffects ?? []).map((e) => e.trim().toLowerCase()),
  );

  const qualifiers: string[] = [];
  if (effects.has("extendedart")) qualifiers.push("Extended Art");
  else if (options.borderColor?.trim().toLowerCase() === "borderless")
    qualifiers.push("Borderless");
  else if (effects.has("showcase")) qualifiers.push("Showcase");
  else if (options.fullArt) qualifiers.push("Full Art");

  if (promos.has("serialized")) qualifiers.push("Serialized");
  if (promos.has("prerelease")) qualifiers.push("Prerelease");
  else if (promos.has("promopack")) qualifiers.push("Promo Pack");
  else if (promos.has("buyabox")) qualifiers.push("Buy-a-Box");

  let baseLabel: string;
  if (normFinish === "nonfoil" || normFinish === "non-foil") {
    baseLabel = "Nonfoil";
  } else if (promos.has("manafoil")) {
    baseLabel = "Mana Foil";
  } else if (promos.has("stepandcompleat")) {
    baseLabel = "Step-and-Compleat Foil";
  } else {
    const parsed = parseCardTreatment(normFinish, options.promoTypes);
    baseLabel =
      parsed.finish === "traditional"
        ? "Foil"
        : FOIL_FINISH_SPECS[parsed.finish].label;
  }

  return qualifiers.length > 0
    ? [...qualifiers, baseLabel].join(" · ")
    : baseLabel;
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

/** Return the natural inspection rotation angle supported for an MTG card layout. */
export function layoutRotationStep(
  layout: string | null | undefined,
  typeLine?: string | null,
): 90 | 180 | null {
  const norm = layout?.trim().toLowerCase() ?? "";
  if (norm === "flip") return 180;
  if (
    norm === "planar" ||
    norm === "split" ||
    norm === "aftermath" ||
    norm === "room" ||
    norm === "battle" ||
    typeLine?.toLowerCase().includes("battle")
  ) {
    return 90;
  }
  return null;
}
