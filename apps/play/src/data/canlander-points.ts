import type { DeckLine } from "./deck-draft";

export const CANADIAN_HIGHLANDER_POINTS_REVISION = "canlander-2026-q4-v1";
export const CANADIAN_HIGHLANDER_MAX_POINTS = 10;
export const CANADIAN_HIGHLANDER_MIN_DECK_SIZE = 100;

/** Canonical Canadian Highlander pointed cards (kept in lockstep with services/application/src/formats.rs). */
const POINTED_ENTRIES: readonly (readonly [string, number])[] = [
  ["Ancestral Recall", 7],
  ["Black Lotus", 7],
  ["Time Walk", 7],
  ["Time Vault", 7],
  ["Thassa's Oracle", 7],
  ["Flash", 5],
  ["Demonic Tutor", 4],
  ["Mana Crypt", 4],
  ["Sol Ring", 4],
  ["Mox Emerald", 3],
  ["Mox Jet", 3],
  ["Mox Pearl", 3],
  ["Mox Ruby", 3],
  ["Mox Sapphire", 3],
  ["Tinker", 3],
  ["Underworld Breach", 3],
  ["Minsc & Boo, Timeless Heroes", 2],
  ["Mana Vault", 2],
  ["Mystical Tutor", 2],
  ["Vampiric Tutor", 2],
  ["Merchant Scroll", 1],
  ["Imperial Seal", 1],
  ["Enlightened Tutor", 1],
  ["Gamble", 1],
  ["Intuition", 1],
  ["Natural Order", 1],
  ["Personal Tutor", 1],
  ["Spellseeker", 1],
  ["Summoner's Pact", 1],
  ["Survival of the Fittest", 1],
  ["Worldly Tutor", 1],
  ["Tolarian Academy", 1],
  ["Gaea's Cradle", 1],
  ["Ancient Tomb", 1],
  ["Strip Mine", 1],
  ["Wasteland", 1],
  ["Library of Alexandria", 1],
  ["Mishra's Workshop", 1],
  ["Bazaar of Baghdad", 1],
  ["Karakas", 1],
  ["Dark Ritual", 1],
  ["Fastbond", 1],
  ["Mox Diamond", 1],
  ["Chrome Mox", 1],
  ["Force of Will", 1],
  ["Mana Drain", 1],
  ["Daze", 1],
  ["Mental Misstep", 1],
  ["Mind Twist", 1],
  ["Balance", 1],
  ["Channel", 1],
  ["Demonic Consultation", 1],
  ["Tainted Pact", 1],
  ["Doomsday", 1],
  ["Gifts Ungiven", 1],
  ["Oath of Druids", 1],
  ["Price of Progress", 1],
  ["True-Name Nemesis", 1],
  ["Oko, Thief of Crowns", 1],
  ["White Plume Adventurer", 1],
  ["Seasoned Dungeoneer", 1],
  ["Nadu, Winged Wisdom", 1],
  ["Psychic Frog", 1],
  ["Orcish Bowmasters", 1],
  ["Dig Through Time", 1],
  ["Treasure Cruise", 1],
  ["Timetwister", 1],
  ["Wheel of Fortune", 1],
  ["Yawgmoth's Will", 1],
  ["Uro, Titan of Nature's Wrath", 1],
];

const normalizeName = (name: string): string =>
  name.trim().replaceAll("’", "'").toLowerCase();

const POINTS_MAP = new Map<string, number>(
  POINTED_ENTRIES.map(([name, pts]) => [normalizeName(name), pts]),
);

export type PointedCardHit = { name: string; points: number };

export type CanlanderDeckSummary = {
  revision: string;
  mainCount: bigint;
  totalPoints: number;
  maxPoints: number;
  pointedCards: readonly PointedCardHit[];
  hasDisallowedSections: boolean;
  warnings: readonly string[];
};

export function isCanadianHighlanderFormat(format: {
  id?: string;
  key?: string;
  name: string;
}): boolean {
  const key = (format.key ?? "").trim().toLowerCase();
  const name = format.name.trim().toLowerCase();
  return (
    key === "canadian-highlander" ||
    name === "canadian highlander" ||
    name === "canlander"
  );
}

export function cardPointsInCanlander(name: string): number {
  return POINTS_MAP.get(normalizeName(name)) ?? 0;
}

export interface SyncedCanlanderManifest {
  readonly sourceUrl: string;
  readonly fetchedAtRfc3339: string;
  readonly contentDigest: string;
  readonly entries: readonly {
    readonly cardName: string;
    readonly normalizedName: string;
    readonly points: number;
  }[];
}

/**
 * Evaluate a Canadian Highlander deck live inside the Deck Builder.
 * Uses the live server-synced points manifest when available, falling back to
 * the embedded canonical list otherwise.
 */
export function evaluateCanlanderDeck(
  entries: readonly DeckLine[],
  syncedManifest?: SyncedCanlanderManifest,
): CanlanderDeckSummary {
  const activeMap =
    syncedManifest && syncedManifest.entries.length > 0
      ? new Map(
          syncedManifest.entries.map((e) => [
            normalizeName(e.normalizedName || e.cardName),
            e.points,
          ]),
        )
      : POINTS_MAP;
  const activeRevision =
    syncedManifest && syncedManifest.entries.length > 0
      ? syncedManifest.contentDigest
      : CANADIAN_HIGHLANDER_POINTS_REVISION;

  let mainCount = 0n;
  let hasDisallowedSections = false;
  const pointedByKey = new Map<string, PointedCardHit>();

  for (const entry of entries) {
    const qty = BigInt(entry.quantity);
    if (qty <= 0n) continue;
    if (entry.section === "considering") continue;
    if (entry.section !== "main") {
      hasDisallowedSections = true;
      continue;
    }
    mainCount += qty;
    const key = normalizeName(entry.name);
    const pts = activeMap.get(key);
    if (pts !== undefined && !pointedByKey.has(key)) {
      pointedByKey.set(key, { name: entry.name, points: pts });
    }
  }

  const pointedCards = [...pointedByKey.values()].sort(
    (a, b) => b.points - a.points || a.name.localeCompare(b.name),
  );
  const totalPoints = pointedCards.reduce((sum, item) => sum + item.points, 0);
  const warnings: string[] = [];

  if (totalPoints > CANADIAN_HIGHLANDER_MAX_POINTS) {
    warnings.push(
      `Over budget: ${totalPoints} / ${CANADIAN_HIGHLANDER_MAX_POINTS} pts.`,
    );
  }
  if (hasDisallowedSections) {
    warnings.push(
      "Canadian Highlander forbids sideboard, commander, and companion sections.",
    );
  }
  if (mainCount < BigInt(CANADIAN_HIGHLANDER_MIN_DECK_SIZE)) {
    warnings.push(
      `Needs at least ${CANADIAN_HIGHLANDER_MIN_DECK_SIZE} main-deck cards (${mainCount.toString()} currently).`,
    );
  }

  return {
    revision: activeRevision,
    mainCount,
    totalPoints,
    maxPoints: CANADIAN_HIGHLANDER_MAX_POINTS,
    pointedCards,
    hasDisallowedSections,
    warnings,
  };
}
