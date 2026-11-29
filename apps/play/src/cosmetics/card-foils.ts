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
 * The 11 Spellwake WebGL2 card foil treatments covering every official MTG
 * finish & promoType from Alpha through 2026:
 * 0: Nonfoil, 1: Traditional, 2: Etched, 3: Galaxy, 4: Surge,
 * 5: Fractured, 6: Halo, 7: Gilded, 8: Neon Ink, 9: Pattern Foil,
 * 10: Double Rainbow (Serialized).
 */
export type FoilFinishSpec = {
  id: FoilFinishId;
  shaderIndex: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10;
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
      subtitle: "Counter-Sweep Prismatic & Serial Plaque",
      hasGlints: true,
      badgeColor: "#ffd66b",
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

/** Map any API, Scryfall, or display finish label to one of the 11 foil shaders. */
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
