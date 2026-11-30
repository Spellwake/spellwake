/**
 * Commander Bracket (1..5) metadata, spoiler-free public badge formatting,
 * and client-side deterministic floor preview for deckbuilder and lobby pods.
 */

export type CommanderBracket = 1 | 2 | 3 | 4 | 5;

export type BracketLayer2Source = "llm_verified" | "floor_only";

export interface CommanderBracketMeta {
  readonly bracket: CommanderBracket;
  readonly name: string;
  readonly summary: string;
  readonly maxGameChangers: number | null;
}

export const COMMANDER_BRACKETS: readonly CommanderBracketMeta[] = [
  {
    bracket: 1,
    name: "Exhibition",
    summary: "Theme-first casual decks; zero Game Changers, zero MLD, zero 2-card combos.",
    maxGameChangers: 0,
  },
  {
    bracket: 2,
    name: "Core",
    summary: "Precon-level Commander experience; zero Game Changers, zero MLD, zero chained extra turns.",
    maxGameChangers: 0,
  },
  {
    bracket: 3,
    name: "Upgraded",
    summary: "Tuned synergy decks; up to 3 Game Changers, late-game combos only, zero MLD.",
    maxGameChangers: 3,
  },
  {
    bracket: 4,
    name: "Optimized",
    summary: "High-power Commander; unrestricted Game Changers, fast mana, MLD, and early combos.",
    maxGameChangers: null,
  },
  {
    bracket: 5,
    name: "cEDH",
    summary: "Competitive EDH metagame decks built for maximum efficiency and early wins.",
    maxGameChangers: null,
  },
] as const;

export function getCommanderBracketMeta(
  bracket: CommanderBracket,
): CommanderBracketMeta {
  return COMMANDER_BRACKETS[bracket - 1]!;
}

export interface BracketCardPreviewInput {
  readonly name: string;
  readonly quantity: number;
  readonly isGameChanger?: boolean;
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
  readonly twoCardCombos: readonly TwoCardComboSpec[];
  readonly gameChangerCount?: number | null | undefined;
  readonly publishedAt?: string | null | undefined;
}

export function evaluateClientBracketPreview(
  cards: readonly BracketCardPreviewInput[],
  syncedManifest?: SyncedCommanderBracketManifest | null,
): OwnerBracketAssessment {
  let gameChangerCount = 0;
  let mldCount = 0;
  let extraTurnCount = 0;
  let nonlandTutorCount = 0;
  let includesUb = false;

  const normalize = (raw: string) =>
    raw.trim().replace(/\u2019/g, "'").toLowerCase();
  const mldSet = syncedManifest
    ? new Set(syncedManifest.mldCardNames.map(normalize))
    : null;
  const extraTurnSet = syncedManifest
    ? new Set(syncedManifest.extraTurnCardNames.map(normalize))
    : null;
  const tutorSet = syncedManifest
    ? new Set(syncedManifest.nonlandTutorCardNames.map(normalize))
    : null;

  const presentNames = new Set<string>();
  for (const card of cards) {
    if (card.quantity <= 0) continue;
    const normalized = normalize(card.name);
    presentNames.add(normalized);
    if (card.isGameChanger) gameChangerCount += card.quantity;
    if (card.isMassLandDenial || mldSet?.has(normalized)) {
      mldCount += card.quantity;
    }
    if (card.isExtraTurn || extraTurnSet?.has(normalized)) {
      extraTurnCount += card.quantity;
    }
    if (card.isNonlandTutor || tutorSet?.has(normalized)) {
      nonlandTutorCount += card.quantity;
    }
    if (card.isUniversesBeyond) includesUb = true;
  }

  let hasEarlyCombo = false;
  let hasLateCombo = false;
  const activeCombos =
    syncedManifest && syncedManifest.twoCardCombos.length > 0
      ? syncedManifest.twoCardCombos
      : KNOWN_TWO_CARD_COMBOS;
  for (const combo of activeCombos) {
    if (
      presentNames.has(normalize(combo.cardA)) &&
      presentNames.has(normalize(combo.cardB))
    ) {
      if (combo.earlyGame) hasEarlyCombo = true;
      else hasLateCombo = true;
    }
  }

  let floor: CommanderBracket = 1;
  const tags: string[] = [];
  const reasons: string[] = [];

  if (mldCount > 0) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("Mass Land Denial");
    reasons.push(`${mldCount} mass land denial card(s) require Bracket 4+.`);
  }
  if (hasEarlyCombo) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("Early 2-Card Combo");
    reasons.push("Early-game 2-card infinite combo requires Bracket 4+.");
  } else if (hasLateCombo) {
    floor = Math.max(floor, 3) as CommanderBracket;
    tags.push("Late 2-Card Combo");
    reasons.push("Late-game 2-card infinite combo requires Bracket 3+.");
  }
  if (gameChangerCount >= 4) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("4+ Game Changers");
    reasons.push(`${gameChangerCount} Game Changers require Bracket 4+.`);
  } else if (gameChangerCount >= 1) {
    floor = Math.max(floor, 3) as CommanderBracket;
    tags.push(`${gameChangerCount} Game Changer${gameChangerCount === 1 ? "" : "s"}`);
    reasons.push(`${gameChangerCount} Game Changer(s) require Bracket 3+.`);
  }
  if (extraTurnCount >= 3) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("Chained Extra Turns");
    reasons.push(`${extraTurnCount} extra-turn spells require Bracket 4+.`);
  }
  if (nonlandTutorCount >= 6) {
    floor = Math.max(floor, 4) as CommanderBracket;
    tags.push("High Tutor Density");
    reasons.push(`${nonlandTutorCount} nonland tutors raise floor to Bracket 4+.`);
  } else if (nonlandTutorCount >= 3) {
    floor = Math.max(floor, 3) as CommanderBracket;
    tags.push("Moderate Tutor Density");
    reasons.push(`${nonlandTutorCount} nonland tutors raise floor to Bracket 3+.`);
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
