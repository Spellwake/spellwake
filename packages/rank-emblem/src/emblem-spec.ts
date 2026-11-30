/**
 * Canonical 26-model 3D circular portrait-seal specification for Spellwake:
 *
 * 1. Ranked Portrait Seals (21 custom-sculpted models):
 *    - 5 Tiered Divisions (Bronze, Silver, Gold, Platinum, Diamond) x 4 Row B Knight Chevron
 *      Subdivisions (IV, III, II, I) = 20 models:
 *        * 6 o'clock (bottom): forged hexagonal armor signet shield with sculpted 3D Roman numeral (IV..I)
 *        * 12 o'clock (top): locked Row B Knight Chevron progression tailored to each tier's material:
 *            IV  = flush downward-pointing beveled chevron pip
 *            III = sharp sculpted V-chevron brow crest hugging a narrow top arc
 *            II  = sweeping double-curved layered brow arch with pointed beveled center peak
 *            I   = compact sculpted upturned Knight-Chevron horned crown + bright faceted tier gemstone
 *    - 1 Apex Model: Mythic (Royal Phoenix Obsidian) - smooth museum-polished gunmetal-obsidian &
 *      burnished mythic-gold filigree, layered crimson-and-gold phoenix lower wings, glowing mythic
 *      amber-ruby octagon gem at 6 o'clock, and calm sovereign crown + top gem at 12 o'clock.
 *
 * 2. Official Patreon Supporter Portrait Seals (5 custom-sculpted models matching Spellwake D2 coins):
 *    - Initiate (Tier I): Matte obsidian-navy & antique brass · compact 6 o'clock 8-point Compass Rose
 *    - Adept (Tier II): Luminous glacial moonstone-teal & silver · compact 6 o'clock Crescent Moon & Star
 *    - Mage (Tier III): Stormglass indigo, champagne gold & cyan · compact 6 o'clock Arcane Star & Lightning
 *    - Archmage (Tier IV): Astral midnight-slate & gleaming platinum · compact 6 o'clock Orbital Astrolabe
 *    - Benefactor (Tier V): 24k heirloom gold & sovereign crimson · compact 6 o'clock Royal Crown & Ruby
 *    Higher Patreon tiers automatically inherit every lower tier's seal (`getUnlockedPatreonTiers`).
 *
 * Visibility rule:
 * - Ranked matchmaking / versus screens ALWAYS display the player's Rank portrait seal.
 * - All other surfaces (profile, lobby, social, casual/open play) honor the player's
 *   Badge choice (`none`, `rank`, or any unlocked Patreon tier seal).
 */

export const RANK_TIERS = [
  "bronze",
  "silver",
  "gold",
  "platinum",
  "diamond",
  "mythic",
] as const;

export type RankTier = (typeof RANK_TIERS)[number];

export const RANK_DIVISIONS = [4, 3, 2, 1] as const;

export type RankDivision = (typeof RANK_DIVISIONS)[number];

export const PATREON_TIERS = [
  "initiate",
  "adept",
  "mage",
  "archmage",
  "benefactor",
] as const;

export type PatreonTier = (typeof PATREON_TIERS)[number];

export type SealPaletteKey = RankTier | PatreonTier;

export type PortraitBadgeChoice = "none" | "rank" | "supporter";
export type PortraitBadgeSelection =
  | "none"
  | "rank"
  | `patreon:${PatreonTier}`;

export type PortraitDisplayContext =
  | "ranked_matchmaking"
  | "competitive"
  | "social"
  | "profile"
  | "casual";

export const DEFAULT_UNBADGED_SEAL_ID = "default-unbadged" as const;

export type RankedSealId =
  | "ranked-mythic"
  | `ranked-${Exclude<RankTier, "mythic">}-${RankDivision}`;

export type PatreonSealId = `patreon-${PatreonTier}`;

export type PortraitSealId =
  | typeof DEFAULT_UNBADGED_SEAL_ID
  | RankedSealId
  | PatreonSealId;

/** Canonical calibrated 512px 2D baked WebP portrait aperture (from work/meshy-seal-2d/manifest.json). */
export const BAKED_SEAL_APERTURE = {
  resolution: 512,
  centerRatio: [0.5, 0.5] as const,
  diameterPercent: 52.632,
  /** Outer seal diameter / inner avatar diameter (~1.90x so the avatar fits snugly behind the inner bevel). */
  frameToAvatarScale: 100 / 52.632,
} as const;

/** Shared circular portrait mount geometry shared by all 26 circular portrait seals. */
export const PORTRAIT_APERTURE = {
  /** Radius of the circular Magic card-art avatar disk inside the seal. */
  radius: 0.59,
  /** Vertical center of the circular portrait aperture. */
  centerY: 0.0,
  /** Inner shoulder radius of the sculpted bezel ring surrounding the avatar. */
  bezelRadius: 0.645,
} as const;

export interface TierMaterialPalette {
  readonly tier: SealPaletteKey;
  readonly label: string;
  readonly subtitle?: string;
  readonly primaryMetal: number;
  readonly secondaryTrim: number;
  readonly darkShadow: number;
  readonly coreAccent: number;
  readonly coreEmissive: number;
  readonly metalness: number;
  readonly roughness: number;
  readonly clearcoat: number;
}

export const TIER_PALETTES: Readonly<Record<RankTier, TierMaterialPalette>> = {
  bronze: {
    tier: "bronze",
    label: "Bronze",
    primaryMetal: 0x9f6843,
    secondaryTrim: 0xcf9364,
    darkShadow: 0x331c10,
    coreAccent: 0xe87b1e,
    coreEmissive: 0xffa428,
    metalness: 0.84,
    roughness: 0.34,
    clearcoat: 0.24,
  },
  silver: {
    tier: "silver",
    label: "Silver",
    primaryMetal: 0xb4c0ce,
    secondaryTrim: 0xe6eef8,
    darkShadow: 0x242e3d,
    coreAccent: 0xb8dcff,
    coreEmissive: 0xdcf0ff,
    metalness: 0.88,
    roughness: 0.27,
    clearcoat: 0.38,
  },
  gold: {
    tier: "gold",
    label: "Gold",
    primaryMetal: 0xdba43c,
    secondaryTrim: 0xf6d378,
    darkShadow: 0x3d2708,
    coreAccent: 0xe87e12,
    coreEmissive: 0xffb624,
    metalness: 0.9,
    roughness: 0.25,
    clearcoat: 0.42,
  },
  platinum: {
    tier: "platinum",
    label: "Platinum",
    primaryMetal: 0xc8d5d8,
    secondaryTrim: 0x4b827b,
    darkShadow: 0x13292c,
    coreAccent: 0x22d6c0,
    coreEmissive: 0x62fff0,
    metalness: 0.88,
    roughness: 0.24,
    clearcoat: 0.56,
  },
  diamond: {
    tier: "diamond",
    label: "Diamond",
    primaryMetal: 0x76b8f5,
    secondaryTrim: 0xdcf3ff,
    darkShadow: 0x162e5e,
    coreAccent: 0x3ac2ff,
    coreEmissive: 0x92f4ff,
    metalness: 0.72,
    roughness: 0.12,
    clearcoat: 0.96,
  },
  mythic: {
    tier: "mythic",
    label: "Mythic",
    subtitle: "Royal Phoenix Obsidian · Smoked Obsidian, Burnished Gold & Crimson Phoenix",
    primaryMetal: 0x3b3b45,
    secondaryTrim: 0xdca756,
    darkShadow: 0x16151d,
    coreAccent: 0xa8120a,
    coreEmissive: 0xff6a14,
    metalness: 0.85,
    roughness: 0.26,
    clearcoat: 0.76,
  },
};

/** Exact 5 approved Patreon supporter tier palettes calibrated to the official D2 coin renders. */
export const PATREON_TIER_PALETTES: Readonly<Record<PatreonTier, TierMaterialPalette>> = {
  initiate: {
    tier: "initiate",
    label: "Initiate",
    subtitle: "Tier I · Smoked Obsidian & Antique Brass · 8-Point Compass Rose",
    primaryMetal: 0x30323c,
    secondaryTrim: 0xc99a59,
    darkShadow: 0x151720,
    coreAccent: 0xe6bf7c,
    coreEmissive: 0x7a4a12,
    metalness: 0.82,
    roughness: 0.35,
    clearcoat: 0.24,
  },
  adept: {
    tier: "adept",
    label: "Adept",
    subtitle: "Tier II · Glacial Moonstone & Silver · Crescent Moon & Star",
    primaryMetal: 0x78b0bf,
    secondaryTrim: 0xe6f0f5,
    darkShadow: 0x1c3a47,
    coreAccent: 0xd4eef7,
    coreEmissive: 0x4b8ea3,
    metalness: 0.82,
    roughness: 0.25,
    clearcoat: 0.56,
  },
  mage: {
    tier: "mage",
    label: "Mage",
    subtitle: "Tier III · Stormglass Indigo & Champagne Gold · Arcane Star",
    primaryMetal: 0x324899,
    secondaryTrim: 0xdcc07a,
    darkShadow: 0x121c46,
    coreAccent: 0x2ec8f2,
    coreEmissive: 0x7af2ff,
    metalness: 0.84,
    roughness: 0.22,
    clearcoat: 0.78,
  },
  archmage: {
    tier: "archmage",
    label: "Archmage",
    subtitle: "Tier IV · Astral Pewter & Platinum · Orbital Astrolabe Rings",
    primaryMetal: 0xc0cad6,
    secondaryTrim: 0x7e879c,
    darkShadow: 0x1f2436,
    coreAccent: 0xe8f0ff,
    coreEmissive: 0x5c6e9e,
    metalness: 0.88,
    roughness: 0.24,
    clearcoat: 0.74,
  },
  benefactor: {
    tier: "benefactor",
    label: "Benefactor",
    subtitle: "Tier V · 24k Heirloom Gold & Wine Crimson · Royal Crown & Ruby",
    primaryMetal: 0xd69d38,
    secondaryTrim: 0x75101b,
    darkShadow: 0x29070d,
    coreAccent: 0x990b18,
    coreEmissive: 0xff2c38,
    metalness: 0.9,
    roughness: 0.23,
    clearcoat: 0.82,
  },
};

export interface PortraitSealCatalogEntry {
  readonly id: PortraitSealId;
  readonly kind: "default" | "ranked" | "patreon";
  readonly tier?: RankTier;
  readonly division?: RankDivision | null;
  readonly patreonTier?: PatreonTier;
  readonly label: string;
}

/** Complete 27-model canonical Spellwake Portrait Seal catalog (1 Default + 21 Ranked + 5 Official Patreon). */
export const PORTRAIT_SEAL_CATALOG: readonly PortraitSealCatalogEntry[] = [
  {
    id: DEFAULT_UNBADGED_SEAL_ID,
    kind: "default",
    label: "No Badge",
  },
  ...RANK_TIERS.flatMap((tier): PortraitSealCatalogEntry[] => {
    if (tier === "mythic") {
      return [
        {
          id: "ranked-mythic",
          kind: "ranked",
          tier: "mythic",
          division: null,
          label: "Mythic",
        },
      ];
    }
    return RANK_DIVISIONS.map((division) => ({
      id: `ranked-${tier}-${division}` as RankedSealId,
      kind: "ranked" as const,
      tier,
      division,
      label: formatRankLabel(tier, division),
    }));
  }),
  ...PATREON_TIERS.map((patreonTier) => ({
    id: `patreon-${patreonTier}` as PatreonSealId,
    kind: "patreon" as const,
    patreonTier,
    label: PATREON_TIER_PALETTES[patreonTier].label,
  })),
];

export function supportsDivisionBand(tier: RankTier): boolean {
  return tier !== "mythic";
}

/** Parse any tier name/slug (e.g. "Diamond", "MYTHIC") into a canonical RankTier. */
export function parseRankTier(raw: string | null | undefined): RankTier | null {
  if (!raw) return null;
  const norm = raw.trim().toLowerCase();
  if ((RANK_TIERS as readonly string[]).includes(norm)) {
    return norm as RankTier;
  }
  return null;
}

/** Parse any Patreon tier name/slug (e.g. "Archmage (Tier IV)", "mage") into a canonical PatreonTier. */
export function parsePatreonTier(raw: string | null | undefined): PatreonTier | null {
  if (!raw) return null;
  const low = raw.trim().toLowerCase();
  if (low.includes("benefactor")) return "benefactor";
  if (low.includes("archmage")) return "archmage";
  if (low.includes("mage")) return "mage";
  if (low.includes("adept")) return "adept";
  if (low.includes("initiate")) return "initiate";
  return null;
}

/** Mirror of Postgres `app.rank_division_from_rating`: maps Elo rating inside each bracket to IV..I. */
export function deriveRankDivision(
  tier: RankTier,
  rating: number | string | null | undefined,
): RankDivision | null {
  if (tier === "mythic") return null;
  const bounds: Record<Exclude<RankTier, "mythic">, readonly [number, number]> = {
    bronze: [0, 1100],
    silver: [1100, 1300],
    gold: [1300, 1500],
    platinum: [1500, 1700],
    diamond: [1700, 1900],
  };
  const [lo, hi] = bounds[tier];
  const num = typeof rating === "number" ? rating : Number(rating ?? NaN);
  if (!Number.isFinite(num) || num <= lo) return 4;
  if (num >= hi) return 1;
  const frac = (num - lo) / (hi - lo);
  if (frac >= 0.75) return 1;
  if (frac >= 0.5) return 2;
  if (frac >= 0.25) return 3;
  return 4;
}

export interface RankBadgeInput {
  readonly tier: string;
  readonly division?: number | null | undefined;
  readonly rating?: number | string | null | undefined;
}

export interface ResolvedRankBadge {
  readonly tier: RankTier;
  readonly division: RankDivision | null;
  readonly rating: number;
}

/**
 * Pick a player's highest competitive rank across all formats (matching season peak payout ordering:
 * tier rank descending, then numeric rating descending).
 */
export function pickHighestRank(
  ranks: readonly RankBadgeInput[] | null | undefined,
): ResolvedRankBadge | null {
  if (!ranks || ranks.length === 0) return null;
  let best: ResolvedRankBadge | null = null;
  let bestTierIdx = -1;
  for (const r of ranks) {
    const tier = parseRankTier(r.tier);
    if (!tier) continue;
    const tierIdx = RANK_TIERS.indexOf(tier);
    const numRating = typeof r.rating === "number" ? r.rating : Number(r.rating ?? 0);
    const safeRating = Number.isFinite(numRating) ? numRating : 0;
    const divRaw = r.division;
    const division: RankDivision | null =
      tier === "mythic"
        ? null
        : divRaw === 1 || divRaw === 2 || divRaw === 3 || divRaw === 4
          ? divRaw
          : deriveRankDivision(tier, safeRating);
    if (
      !best ||
      tierIdx > bestTierIdx ||
      (tierIdx === bestTierIdx && safeRating > best.rating)
    ) {
      best = { tier, division, rating: safeRating };
      bestTierIdx = tierIdx;
    }
  }
  return best;
}

/** Convert a rank entry (tier + division/rating) into its canonical PortraitSealId. */
export function rankToSealId(
  rank: RankBadgeInput | null | undefined,
): PortraitSealId {
  if (!rank) return DEFAULT_UNBADGED_SEAL_ID;
  const tier = parseRankTier(rank.tier);
  if (!tier) return DEFAULT_UNBADGED_SEAL_ID;
  if (tier === "mythic") return "ranked-mythic";
  const divRaw = rank.division;
  const division: RankDivision =
    divRaw === 1 || divRaw === 2 || divRaw === 3 || divRaw === 4
      ? divRaw
      : (deriveRankDivision(tier, rank.rating) ?? 4);
  return `ranked-${tier}-${division}`;
}

/** Parse persisted `app.profile.selected_badge` into a typed PortraitBadgeSelection. */
export function parsePortraitBadgeSelection(
  raw: string | null | undefined,
  activePatreonTier?: PatreonTier | null,
): PortraitBadgeSelection {
  if (!raw) return "none";
  const norm = raw.trim().toLowerCase();
  if (!norm || norm === "none") return "none";
  if (norm === "rank") return "rank";
  if (norm === "supporter" || norm === "patron") {
    return activePatreonTier ? `patreon:${activePatreonTier}` : "none";
  }
  if (norm.startsWith("patreon:")) {
    const t = parsePatreonTier(norm.slice("patreon:".length));
    return t ? `patreon:${t}` : "none";
  }
  return "none";
}

/**
 * Downward Patreon tier inheritance: higher supporters unlock their own tier seal plus
 * every lower Patreon tier seal (e.g. Archmage unlocks Initiate, Adept, Mage, and Archmage).
 */
export function getUnlockedPatreonTiers(
  highestTier: PatreonTier | null,
): readonly PatreonTier[] {
  if (!highestTier) return [];
  const idx = PATREON_TIERS.indexOf(highestTier);
  return idx >= 0 ? PATREON_TIERS.slice(0, idx + 1) : [];
}

/**
 * Competitive visibility policy:
 * - Ranked matchmaking / competitive lobbies / loading / in-match plates ALWAYS display
 *   the player's actual competitive rank for THAT specific format (or `default-unbadged` if unranked).
 * - All other surfaces (profile, header, social, casual play) honor the player's equipped
 *   badge (`none` -> `default-unbadged`, `rank` -> highest rank across all formats, or any
 *   unlocked `patreon:<tier>` seal).
 */
export function resolvePortraitBadgeChoice(
  context: PortraitDisplayContext,
  userChoice: PortraitBadgeChoice,
): PortraitBadgeChoice {
  if (context === "ranked_matchmaking" || context === "competitive") return "rank";
  return userChoice;
}

export interface ResolvePortraitSealInput {
  readonly context: PortraitDisplayContext;
  readonly selectedBadge?: string | null | undefined;
  readonly activePatreonTier?: PatreonTier | string | null | undefined;
  /** Highest competitive rank across any format (used when `selectedBadge === "rank"`). */
  readonly highestRank?: RankBadgeInput | null | undefined;
  /** Format-specific competitive rank (ALWAYS used in competitive / ranked_matchmaking contexts). */
  readonly formatRank?: RankBadgeInput | null | undefined;
}

/** Canonical single source of truth mapping player state + surface context to one of the 27 PortraitSealIds. */
export function resolvePortraitSealId(
  input: ResolvePortraitSealInput,
): PortraitSealId {
  if (input.context === "competitive" || input.context === "ranked_matchmaking") {
    return rankToSealId(input.formatRank);
  }
  const activeTier = parsePatreonTier(input.activePatreonTier ?? null);
  const selection = parsePortraitBadgeSelection(input.selectedBadge, activeTier);
  if (selection === "none") return DEFAULT_UNBADGED_SEAL_ID;
  if (selection === "rank") return rankToSealId(input.highestRank);
  const requestedTier = parsePatreonTier(selection.slice("patreon:".length));
  if (!requestedTier || !activeTier) return DEFAULT_UNBADGED_SEAL_ID;
  const unlocked = getUnlockedPatreonTiers(activeTier);
  return unlocked.includes(requestedTier)
    ? `patreon-${requestedTier}`
    : DEFAULT_UNBADGED_SEAL_ID;
}

/** Human-readable display label for any of the 27 PortraitSealIds. */
export function portraitSealLabel(sealId: PortraitSealId): string {
  const entry = PORTRAIT_SEAL_CATALOG.find((e) => e.id === sealId);
  return entry?.label ?? "No Badge";
}

export function formatDivisionRoman(division: RankDivision): string {
  switch (division) {
    case 4:
      return "IV";
    case 3:
      return "III";
    case 2:
      return "II";
    case 1:
      return "I";
  }
}

export function formatRankLabel(
  tier: RankTier,
  division: RankDivision | null,
  mythicRank?: number | null,
): string {
  const base = TIER_PALETTES[tier].label;
  if (tier === "mythic") {
    return mythicRank && Number.isInteger(mythicRank) && mythicRank > 0
      ? `${base} #${mythicRank}`
      : base;
  }
  return division ? `${base} ${formatDivisionRoman(division)}` : base;
}
