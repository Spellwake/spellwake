/**
 * Canonical 8-effect Playmat Effects catalog and deterministic material placements.
 *
 * Clean is the sole free default (zero overhead / bypassed). The seven paid effects
 * span $0.49 to $1.49 (49 to 149 cents) and accept a persisted pattern seed (100-999)
 * so players can randomize placement in Cosmetics and keep that exact look in matches.
 */

export type PlaymatEffectId =
  | "clean"
  | "dusty"
  | "oil_stained"
  | "frayed"
  | "creased"
  | "drink_spill"
  | "lgs_grime"
  | "scorched";

export type PlaymatEffectRarity = "common" | "uncommon" | "rare" | "mythic";

export type PlaymatEffectSpec = {
  readonly id: PlaymatEffectId;
  readonly canonicalId: string;
  readonly previewId: string;
  readonly assetRef: string;
  readonly name: string;
  readonly description: string;
  readonly isFree: boolean;
  readonly priceCents: 0 | 49 | 99 | 149;
  readonly priceLabel: string | null;
  readonly rarity: PlaymatEffectRarity;
  readonly defaultSeed: number;
};

export type PlaymatEffectSelection = {
  readonly id: PlaymatEffectId;
  readonly seed: number;
};

export const PLAYMAT_EFFECT_SEED_MIN = 100;
export const PLAYMAT_EFFECT_SEED_MAX = 999;

export const PLAYMAT_EFFECTS: readonly PlaymatEffectSpec[] = [
  {
    id: "clean",
    canonicalId: "e0000004-0001-4000-8000-000000000001",
    previewId: "preview-playmat_effect-clean",
    assetRef: "effect:playmat:clean",
    name: "Clean",
    description: "Fresh out of the tube with zero wear, stains, or creases.",
    isFree: true,
    priceCents: 0,
    priceLabel: null,
    rarity: "common",
    defaultSeed: 0,
  },
  {
    id: "dusty",
    canonicalId: "e0000004-0001-4000-8000-000000000002",
    previewId: "preview-playmat_effect-dusty",
    assetRef: "effect:playmat:dusty",
    name: "Dusty & Chalky",
    description:
      "Fine settled tabletop dust in outer corners with soft swept card-slide trails.",
    isFree: false,
    priceCents: 49,
    priceLabel: "$0.49",
    rarity: "common",
    defaultSeed: 214,
  },
  {
    id: "oil_stained",
    canonicalId: "e0000004-0001-4000-8000-000000000003",
    previewId: "preview-playmat_effect-oil_stained",
    assetRef: "effect:playmat:oil_stained",
    name: "Oil Stained",
    description:
      "Translucent snack and hand oil blots soaking darker into the playmat weave.",
    isFree: false,
    priceCents: 99,
    priceLabel: "$0.99",
    rarity: "common",
    defaultSeed: 347,
  },
  {
    id: "frayed",
    canonicalId: "e0000004-0001-4000-8000-000000000004",
    previewId: "preview-playmat_effect-frayed",
    assetRef: "effect:playmat:frayed",
    name: "Frayed & Fuzzy",
    description:
      "Unraveled edge threads, clustered fabric pilling fuzz, and worn forearm abrasion.",
    isFree: false,
    priceCents: 99,
    priceLabel: "$0.99",
    rarity: "uncommon",
    defaultSeed: 512,
  },
  {
    id: "creased",
    canonicalId: "e0000004-0001-4000-8000-000000000005",
    previewId: "preview-playmat_effect-creased",
    assetRef: "effect:playmat:creased",
    name: "Rolled & Creased",
    description:
      "Matte neoprene tube-roll waves, soft backpack quarter-fold memory, and lifted side curls.",
    isFree: false,
    priceCents: 99,
    priceLabel: "$0.99",
    rarity: "uncommon",
    defaultSeed: 641,
  },
  {
    id: "drink_spill",
    canonicalId: "e0000004-0001-4000-8000-000000000006",
    previewId: "preview-playmat_effect-drink_spill",
    assetRef: "effect:playmat:drink_spill",
    name: "Coffee Ring & Spill",
    description:
      "Dried mug ring with dark capillary rim, secondary ring, and cloth-soaked spill stain.",
    isFree: false,
    priceCents: 149,
    priceLabel: "$1.49",
    rarity: "rare",
    defaultSeed: 387,
  },
  {
    id: "lgs_grime",
    canonicalId: "e0000004-0001-4000-8000-000000000007",
    previewId: "preview-playmat_effect-lgs_grime",
    assetRef: "effect:playmat:lgs_grime",
    name: "LGS Veteran Grime",
    description:
      "Darkened wrist-rest patina along the bottom edge, handled corners, and bottom-left deck outline.",
    isFree: false,
    priceCents: 149,
    priceLabel: "$1.49",
    rarity: "rare",
    defaultSeed: 733,
  },
  {
    id: "scorched",
    canonicalId: "e0000004-0001-4000-8000-000000000008",
    previewId: "preview-playmat_effect-scorched",
    assetRef: "effect:playmat:scorched",
    name: "Ember Scorched",
    description:
      "Singed corner with toasted-amber heat halo, carbonized soot core, and stray ember burns.",
    isFree: false,
    priceCents: 149,
    priceLabel: "$1.49",
    rarity: "mythic",
    defaultSeed: 905,
  },
];

const EFFECT_BY_KEY = new Map<string, PlaymatEffectSpec>();
for (const fx of PLAYMAT_EFFECTS) {
  EFFECT_BY_KEY.set(fx.id, fx);
  EFFECT_BY_KEY.set(fx.canonicalId, fx);
  EFFECT_BY_KEY.set(fx.previewId, fx);
  EFFECT_BY_KEY.set(fx.assetRef, fx);
}

/** Resolve any effect ID, canonical UUID, preview ID, or asset ref. */
export function resolvePlaymatEffect(
  idOrRef: string | null | undefined,
): PlaymatEffectSpec | null {
  if (!idOrRef) return null;
  return EFFECT_BY_KEY.get(idOrRef) ?? null;
}

/** Return the spec for a known PlaymatEffectId (defaults cleanly to Clean). */
export function playmatEffectSpec(id: PlaymatEffectId): PlaymatEffectSpec {
  return EFFECT_BY_KEY.get(id) ?? PLAYMAT_EFFECTS[0]!;
}

/** Clamp a persisted seed into the valid deterministic range. */
export function normalizePlaymatEffectSeed(
  seed: number | null | undefined,
  fallback: number,
): number {
  if (typeof seed !== "number" || !Number.isFinite(seed)) return fallback;
  const rounded = Math.round(seed);
  if (rounded < PLAYMAT_EFFECT_SEED_MIN || rounded > PLAYMAT_EFFECT_SEED_MAX) {
    return fallback;
  }
  return rounded;
}

export type WornPlaymatId = Exclude<PlaymatEffectId, "clean">;

const alternateSeeds: Record<WornPlaymatId, number> = {
  dusty: 337,
  oil_stained: 470,
  frayed: 635,
  creased: 764,
  drink_spill: 512,
  lgs_grime: 856,
  scorched: 782,
};

function effectPath(id: WornPlaymatId, seed: number, table: boolean) {
  const layer = table && id === "lgs_grime" ? "lgs_grime_table" : id;
  return `materials/playmats/effects/${layer}-${seed}.webp` as const;
}

export const PLAYMAT_EFFECT_MAPS = PLAYMAT_EFFECTS.flatMap(
  ({ id, defaultSeed }) => {
    if (id === "clean") return [];
    return [defaultSeed, alternateSeeds[id]].flatMap((seed) =>
      id === "lgs_grime"
        ? [effectPath(id, seed, false), effectPath(id, seed, true)]
        : [effectPath(id, seed, false)],
    );
  },
);

/** The reviewed seeds use the original coordinates. Other seeds move the same
 * deposits smoothly, pinning all four edges to keep the stitching registered. */
export function playmatPattern(
  effect: PlaymatEffectSelection | undefined,
  table: boolean,
) {
  if (!effect || effect.id === "clean") return null;
  const id = effect.id;
  const primary = playmatEffectSpec(id).defaultSeed,
    second = alternateSeeds[id];
  const seed = normalizePlaymatEffectSeed(effect.seed, primary);
  const exact = seed === primary || seed === second;
  const alt = exact ? seed === second : (seed * 97) % 223 < 111;
  const strength =
    id === "creased"
      ? 0.062
      : id === "frayed" || id === "dusty" || id === "scorched"
        ? 0.085
        : 0.156;
  const shift = (n: number) =>
    exact ? 0 : strength * ((2 * ((seed * n) % 997)) / 997 - 1);
  return {
    id,
    seed,
    alt,
    table,
    dx: shift(619),
    dy: shift(347),
    path: effectPath(id, alt ? second : primary, table),
  };
}
export type PlaymatPattern = NonNullable<ReturnType<typeof playmatPattern>>;
