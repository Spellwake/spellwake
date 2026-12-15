/**
 * Commander Bracket (1..5) metadata (WotC Dec 14, 2026 Beta Update),
 * spoiler-free public badge formatting, and client-side deterministic
 * floor preview for deckbuilder and lobby pods.
 */

export type CommanderBracket = 1 | 2 | 3 | 4 | 5;

export type BracketLayer2Source = "llm_verified" | "floor_only";

export interface CommanderBracketMeta {
  readonly bracket: CommanderBracket;
  readonly name: string;
  readonly color: string;
  readonly summary: string;
  readonly maxGameChangers: number | null;
  readonly maxPermanentFastMana: number | null;
}

export const COMMANDER_BRACKETS: readonly CommanderBracketMeta[] = [
  {
    bracket: 1,
    name: "Exhibition",
    color: "#0e9488",
    summary: "Theme and fun over raw power",
    maxGameChangers: 0,
    maxPermanentFastMana: 0,
  },
  {
    bracket: 2,
    name: "Battlecruiser",
    color: "#2563eb",
    summary: "Traditional Commander with incremental, focused game plans",
    maxGameChangers: 0,
    maxPermanentFastMana: 0,
  },
  {
    bracket: 3,
    name: "Clash",
    color: "#7c3aed",
    summary:
      "More disruption, consistency, and power. Up to 3 Game Changers, no fast mana or 2-card combos.",
    maxGameChangers: 3,
    maxPermanentFastMana: 0,
  },
  {
    bracket: 4,
    name: "High-Power",
    color: "#ea580c",
    summary:
      "Explosive, well-tuned decks. Up to 6 Game Changers (up to 3 fast mana), combos and extra turns allowed, no MLD.",
    maxGameChangers: 6,
    maxPermanentFastMana: 3,
  },
  {
    bracket: 5,
    name: "Unlimited",
    color: "#dc2626",
    summary:
      "Strongest possible decks prioritizing victory, including cEDH, with no restrictions.",
    maxGameChangers: null,
    maxPermanentFastMana: null,
  },
] as const;

/** Canonical WotC Dec 14, 2026 Permanent Fast Mana Game Changers (Sol Ring excluded). */
export const PERMANENT_FAST_MANA_CARDS: readonly string[] = [
  "ancient tomb",
  "chrome mox",
  "gaea's cradle",
  "gemstone caverns",
  "grim monolith",
  "lion's eye diamond",
  "mana vault",
  "mishra's workshop",
  "mox amber",
  "mox diamond",
  "mox opal",
  "serra's sanctum",
];

export function getCommanderBracketMeta(
  bracket: CommanderBracket,
): CommanderBracketMeta {
  return COMMANDER_BRACKETS[bracket - 1]!;
}

export interface BracketCardPreviewInput {
  readonly name: string;
  readonly quantity: number;
  readonly isGameChanger?: boolean;
  readonly isPermanentFastMana?: boolean;
  readonly isUniversesBeyond?: boolean;
  readonly isMassLandDenial?: boolean;
  readonly isExtraTurn?: boolean;
  readonly isNonlandTutor?: boolean;
}

export interface PublicBracketBadge {
  readonly assessedBracket: CommanderBracket;
  readonly deterministicFloor: CommanderBracket;
  readonly layer2Source: BracketLayer2Source;
  readonly includesUb: boolean;
  readonly publicTags: readonly string[];
  readonly label: string;
  readonly isFloorFallback: boolean;
}

export interface OwnerBracketAssessment extends PublicBracketBadge {
  readonly gameChangerCount: number;
  readonly permanentFastManaCount: number;
  readonly gameChangerCards: readonly string[];
  readonly permanentFastManaCards: readonly string[];
  readonly mldCards: readonly string[];
  readonly extraTurnCards: readonly string[];
  readonly twoCardComboPairs: readonly (readonly [string, string])[];
  readonly ownerExplanation: string;
}

export interface TwoCardComboSpec {
  readonly cardA: string;
  readonly cardB: string;
  readonly earlyGame: boolean;
}

const KNOWN_TWO_CARD_COMBOS: readonly TwoCardComboSpec[] = [
  { cardA: "thassa's oracle", cardB: "demonic consultation", earlyGame: true },
  { cardA: "thassa's oracle", cardB: "tainted pact", earlyGame: true },
  { cardA: "underworld breach", cardB: "brain freeze", earlyGame: true },
  { cardA: "underworld breach", cardB: "lion's eye diamond", earlyGame: true },
  { cardA: "isochron scepter", cardB: "dramatic reversal", earlyGame: true },
  { cardA: "basalt monolith", cardB: "kinnan, bonder prodigy", earlyGame: true },
  { cardA: "devoted druid", cardB: "swift reconfiguration", earlyGame: true },
  { cardA: "heliod, sun-crowned", cardB: "walking ballista", earlyGame: false },
  { cardA: "kiki-jiki, mirror breaker", cardB: "zealous conscripts", earlyGame: false },
  { cardA: "kiki-jiki, mirror breaker", cardB: "felidar guardian", earlyGame: false },
  { cardA: "splinter twin", cardB: "deceiver exarch", earlyGame: false },
  { cardA: "splinter twin", cardB: "pestermite", earlyGame: false },
  { cardA: "exquisite blood", cardB: "sanguine bond", earlyGame: false },
  { cardA: "niv-mizzet, parun", cardB: "curiosity", earlyGame: false },
];

export interface SyncedCommanderBracketManifest {
  readonly id?: string | null | undefined;
  readonly sourceDigest: string;
  readonly mldCardNames: readonly string[];
  readonly extraTurnCardNames: readonly string[];
  readonly nonlandTutorCardNames: readonly string[];
  readonly permanentFastManaCardNames?: readonly string[] | undefined;
  readonly twoCardCombos: readonly TwoCardComboSpec[];
  readonly gameChangerCount?: number | null | undefined;
  readonly publishedAt?: string | null | undefined;
}

function normalizeBracketCardName(raw: string): string {
  return raw.trim().replace(/[\u2018\u2019]/g, "'").toLowerCase();
}

function frontFaceCardName(normalized: string): string | null {
  const idx = normalized.indexOf(" // ");
  return idx >= 0 ? normalized.slice(0, idx).trim() : null;
}

/**
 * Returns true when `name` matches one of WotC's Permanent Fast Mana Game Changers
 * (using the synced manifest list when available, otherwise the canonical 12-card list).
 */
export function isPermanentFastManaCard(
  name: string,
  syncedManifest?: SyncedCommanderBracketManifest | null,
): boolean {
  const normalized = normalizeBracketCardName(name);
  const front = frontFaceCardName(normalized);
  const source =
    syncedManifest?.permanentFastManaCardNames ?? PERMANENT_FAST_MANA_CARDS;
  for (const entry of source) {
    const target = normalizeBracketCardName(entry);
    if (target === normalized || (front !== null && target === front)) {
      return true;
    }
  }
  return false;
}

export function evaluateClientBracketPreview(
  cards: readonly BracketCardPreviewInput[],
  syncedManifest?: SyncedCommanderBracketManifest | null,
): OwnerBracketAssessment {
  let gameChangerCount = 0;
  let permanentFastManaCount = 0;
  let mldCount = 0;
  let extraTurnCount = 0;
  let includesUb = false;
  const gameChangerCards: string[] = [];
  const permanentFastManaCards: string[] = [];
  const mldCards: string[] = [];
  const extraTurnCards: string[] = [];
  const seenGc = new Set<string>();
  const seenFastMana = new Set<string>();
  const seenMld = new Set<string>();
  const seenExtraTurn = new Set<string>();

  const normalize = normalizeBracketCardName;
  const frontFace = frontFaceCardName;
  const mldSet = syncedManifest
    ? new Set(syncedManifest.mldCardNames.map(normalize))
    : null;
  const extraTurnSet = syncedManifest
    ? new Set(syncedManifest.extraTurnCardNames.map(normalize))
    : null;
  const fastManaSource =
    syncedManifest?.permanentFastManaCardNames ?? PERMANENT_FAST_MANA_CARDS;
  const fastManaSet = new Set(fastManaSource.map(normalize));

  const presentNames = new Set<string>();
  const displayNameByNorm = new Map<string, string>();
  for (const card of cards) {
    if (card.quantity <= 0) continue;
    const normalized = normalize(card.name);
    const front = frontFace(normalized);
    presentNames.add(normalized);
    if (!displayNameByNorm.has(normalized)) {
      displayNameByNorm.set(normalized, card.name);
    }
    if (front) {
      presentNames.add(front);
      if (!displayNameByNorm.has(front)) {
        displayNameByNorm.set(front, card.name);
      }
    }
    const inSet = (set: Set<string> | null) =>
      Boolean(set && (set.has(normalized) || (front !== null && set.has(front))));

    const isFastMana = Boolean(card.isPermanentFastMana || inSet(fastManaSet));
    const isGameChanger = Boolean(card.isGameChanger || isFastMana);
    if (isGameChanger) {
      gameChangerCount += card.quantity;
      if (!seenGc.has(normalized)) {
        seenGc.add(normalized);
        gameChangerCards.push(card.name);
      }
    }
    if (isFastMana) {
      permanentFastManaCount += card.quantity;
      if (!seenFastMana.has(normalized)) {
        seenFastMana.add(normalized);
        permanentFastManaCards.push(card.name);
      }
    }
    if (card.isMassLandDenial || inSet(mldSet)) {
      mldCount += card.quantity;
      if (!seenMld.has(normalized)) {
        seenMld.add(normalized);
        mldCards.push(card.name);
      }
    }
    if (card.isExtraTurn || inSet(extraTurnSet)) {
      extraTurnCount += card.quantity;
      if (!seenExtraTurn.has(normalized)) {
        seenExtraTurn.add(normalized);
        extraTurnCards.push(card.name);
      }
    }
    if (card.isUniversesBeyond) includesUb = true;
  }

  const twoCardComboPairs: [string, string][] = [];
  const seenComboPairs = new Set<string>();
  const activeCombos =
    syncedManifest && syncedManifest.twoCardCombos.length > 0
      ? syncedManifest.twoCardCombos
      : KNOWN_TWO_CARD_COMBOS;
  const resolveComboCard = (raw: string): string | null => {
    const norm = normalize(raw);
    const direct = displayNameByNorm.get(norm);
    if (direct) return direct;
    const front = frontFace(norm);
    return front !== null ? (displayNameByNorm.get(front) ?? null) : null;
  };
  for (const combo of activeCombos) {
    const cardA = resolveComboCard(combo.cardA);
    const cardB = resolveComboCard(combo.cardB);
    if (cardA && cardB) {
      const pairKey = [normalize(cardA), normalize(cardB)].sort().join("||");
      if (!seenComboPairs.has(pairKey)) {
        seenComboPairs.add(pairKey);
        twoCardComboPairs.push([cardA, cardB]);
      }
    }
  }
  const hasTwoCardCombo = twoCardComboPairs.length > 0;

  let floor: CommanderBracket = 1;
  const tags: string[] = [];
  const reasons: string[] = [];

  if (mldCount > 0) {
    floor = Math.max(floor, 5) as CommanderBracket;
    tags.push("Mass Land Denial");
    reasons.push(
      `${mldCount} mass land denial card(s) require Bracket 5 (Unlimited).`,
    );
  }
  if (gameChangerCount >= 7) {
    floor = Math.max(floor, 5) as CommanderBracket;
    tags.push("7+ Game Changers");
    reasons.push(
      `${gameChangerCount} Game Changers require Bracket 5 (Unlimited).`,
    );
  } else if (gameChangerCount >= 4) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("4-6 Game Changers");
    reasons.push(`${gameChangerCount} Game Changers require Bracket 4+.`);
  } else if (gameChangerCount >= 1) {
    floor = Math.max(floor, 3) as CommanderBracket;
    tags.push(
      `${gameChangerCount} Game Changer${gameChangerCount === 1 ? "" : "s"}`,
    );
    reasons.push(`${gameChangerCount} Game Changer(s) require Bracket 3+.`);
  }
  if (permanentFastManaCount >= 4) {
    floor = Math.max(floor, 5) as CommanderBracket;
    tags.push("4+ Fast Mana GCs");
    reasons.push(
      `${permanentFastManaCount} Permanent Fast Mana Game Changers require Bracket 5 (Unlimited).`,
    );
  } else if (permanentFastManaCount >= 1) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("Permanent Fast Mana");
    reasons.push(
      `${permanentFastManaCount} Permanent Fast Mana Game Changer(s) require Bracket 4+.`,
    );
  }
  if (hasTwoCardCombo) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("2-Card Combo");
    reasons.push("2-card combo requires Bracket 4+.");
  }
  if (extraTurnCount >= 2) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("Multiple Extra Turns");
    reasons.push(`${extraTurnCount} extra-turn spells require Bracket 4+.`);
  }

  if (includesUb) {
    tags.push("Includes UB");
  }

  const meta = getCommanderBracketMeta(floor);
  return {
    assessedBracket: floor,
    deterministicFloor: floor,
    layer2Source: "floor_only",
    includesUb,
    publicTags: tags,
    label: `Bracket ${floor}: ${meta.name}`,
    isFloorFallback: true,
    gameChangerCount,
    permanentFastManaCount,
    gameChangerCards,
    permanentFastManaCards,
    mldCards,
    extraTurnCards,
    twoCardComboPairs,
    ownerExplanation:
      reasons.length > 0
        ? reasons.join(" ")
        : "No deterministic floor escalators detected; server synergy review refines final bracket.",
  };
}

/**
 * Strips owner-only explanation and card counts so pod opponents see only
 * spoiler-free bracket badges and high-level public tags.
 */
export function toPublicBracketBadge(
  assessment: OwnerBracketAssessment | PublicBracketBadge,
): PublicBracketBadge {
  const meta = getCommanderBracketMeta(assessment.assessedBracket);
  return {
    assessedBracket: assessment.assessedBracket,
    deterministicFloor: assessment.deterministicFloor,
    layer2Source: assessment.layer2Source,
    includesUb: assessment.includesUb,
    publicTags: [...assessment.publicTags],
    label: `Bracket ${assessment.assessedBracket}: ${meta.name}`,
    isFloorFallback: assessment.layer2Source === "floor_only",
  };
}

export function isCommanderFormatLabel(format: string): boolean {
  const normalized = format.trim().toLowerCase();
  return (
    normalized === "commander" ||
    normalized === "edh" ||
    normalized === "predh" ||
    normalized === "pauper commander" ||
    normalized === "paupercommander"
  );
}

export function describePodBracketMismatch(
  targetBracket: CommanderBracket | null | undefined,
  deckBracket: CommanderBracket | null | undefined,
): string | null {
  if (!targetBracket || !deckBracket) return null;
  if (deckBracket > targetBracket) {
    return `Deck is assessed at Bracket ${deckBracket} (above pod target Bracket ${targetBracket}).`;
  }
  return null;
}
