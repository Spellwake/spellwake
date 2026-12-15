/**
 * Pure mana-curve and color-pip calculation for the shared BuilderListPane
 * dock across Constructed Deck Builder, Limited Deckbuild, Draft Pool, Cube
 * Builder, and Tournament Hub.
 */

export const MANA_CURVE_BUCKET_LABELS = [
  "1−",
  "2",
  "3",
  "4",
  "5",
  "6+",
] as const;

export type ManaCurveBucketIndex = 0 | 1 | 2 | 3 | 4 | 5;

export const MANA_PIP_COLORS = ["W", "U", "B", "R", "G", "C"] as const;
export type ManaPipColor = (typeof MANA_PIP_COLORS)[number];

export type ManaCurveBucket = {
  index: ManaCurveBucketIndex;
  label: (typeof MANA_CURVE_BUCKET_LABELS)[number];
  creatures: number;
  nonCreatures: number;
  total: number;
};

export type ManaPipStat = {
  color: ManaPipColor;
  /** Exact pip count (hybrid pips contribute 0.5 per color). */
  count: number;
  /** Whole percentage share of all colored/explicit-colorless pips (0..100). */
  percent: number;
};

export type ManaCurveSummary = {
  buckets: readonly ManaCurveBucket[];
  totalCards: number;
  creatureCount: number;
  nonCreatureCount: number;
  spellCount: number;
  landCount: number;
  /** Number of non-land cards whose mana value was known (denominator for averageManaValue). */
  knownSpellCount: number;
  /** Average mana value of non-land spells with known MV, or null when no spells exist. */
  averageManaValue: number | null;
  maxBucketTotal: number;
  pips: readonly ManaPipStat[];
  totalPips: number;
};

export type ManaCurveEntryInput = {
  quantity: string | number;
  subLabel?: string | undefined;
  cost?: readonly string[] | undefined;
  manaValue?: number | null | undefined;
};

const LAND_WORD_RE = /\bland\b/i;
const CREATURE_WORD_RE = /\bcreature\b/i;
const PIP_COLOR_SET = new Set<string>(MANA_PIP_COLORS);

/** Parses a non-negative integer copy count from a BuilderListItem quantity string. */
export function parseCurveQuantity(quantity: string | number): number {
  if (typeof quantity === "number") {
    if (!Number.isFinite(quantity) || quantity <= 0) return 0;
    return Math.floor(quantity);
  }
  const trimmed = quantity.trim();
  if (!/^\d+$/.test(trimmed)) return 0;
  const parsed = Number(trimmed);
  if (!Number.isFinite(parsed) || parsed <= 0) return 0;
  return Math.floor(parsed);
}

/** Extracts the front-face type line for split / MDFC / adventure cards. */
function frontFaceTypeLine(subLabel: string | undefined): string {
  if (!subLabel) return "";
  const slashIdx = subLabel.indexOf("//");
  return (slashIdx >= 0 ? subLabel.slice(0, slashIdx) : subLabel).trim();
}

export function isLandEntry(subLabel: string | undefined): boolean {
  return LAND_WORD_RE.test(frontFaceTypeLine(subLabel));
}

export function isCreatureEntry(subLabel: string | undefined): boolean {
  const front = frontFaceTypeLine(subLabel);
  if (LAND_WORD_RE.test(front)) return false;
  return CREATURE_WORD_RE.test(front);
}

/**
 * Derives a numeric mana value from printed mana cost tokens when explicit
 * `manaValue` metadata is omitted. Returns null when the cost is empty and
 * cannot distinguish a 0-MV spell from unloaded metadata.
 */
export function deriveManaValueFromCost(
  cost: readonly string[] | undefined,
): number | null {
  if (!cost || cost.length === 0) return null;
  let total = 0;
  for (const raw of cost) {
    const token = raw.trim().toUpperCase();
    if (!token || token === "X" || token === "Y" || token === "Z") continue;
    if (/^\d+$/.test(token)) {
      total += Number.parseInt(token, 10);
      continue;
    }
    if (token.includes("/")) {
      const parts = token.split("/");
      let maxPart = 1;
      for (const part of parts) {
        if (/^\d+$/.test(part)) {
          maxPart = Math.max(maxPart, Number.parseInt(part, 10));
        }
      }
      total += maxPart;
      continue;
    }
    total += 1;
  }
  return total;
}

/** Resolves an entry's numeric mana value, returning null for lands or unknown metadata. */
export function resolveEntryManaValue(
  entry: Pick<ManaCurveEntryInput, "subLabel" | "cost" | "manaValue">,
): number | null {
  if (isLandEntry(entry.subLabel)) return null;
  if (
    typeof entry.manaValue === "number" &&
    Number.isFinite(entry.manaValue) &&
    entry.manaValue >= 0
  ) {
    return entry.manaValue;
  }
  const fromCost = deriveManaValueFromCost(entry.cost);
  if (fromCost !== null) return fromCost;
  // Known non-land type line with empty mana cost (e.g. Ancestral Vision, Ornithopter, Lotus Petal).
  if (frontFaceTypeLine(entry.subLabel).length > 0) return 0;
  return null;
}

/** Maps a non-negative mana value to one of the six display buckets (1-, 2, 3, 4, 5, 6+). */
export function manaValueToBucketIndex(
  manaValue: number,
): ManaCurveBucketIndex {
  const floored = Math.floor(manaValue);
  if (floored <= 1) return 0;
  if (floored === 2) return 1;
  if (floored === 3) return 2;
  if (floored === 4) return 3;
  if (floored === 5) return 4;
  return 5;
}

/** Returns the curve bucket index for a list item, or null for lands / unresolved cards. */
export function entryCurveBucketIndex(
  entry: Pick<ManaCurveEntryInput, "subLabel" | "cost" | "manaValue">,
): ManaCurveBucketIndex | null {
  const mv = resolveEntryManaValue(entry);
  if (mv === null) return null;
  return manaValueToBucketIndex(mv);
}

/** Adds pip weights from a single card's cost multiplied by `quantity` into `counts`. */
function accumulatePips(
  cost: readonly string[] | undefined,
  quantity: number,
  counts: Record<ManaPipColor, number>,
): void {
  if (!cost || cost.length === 0 || quantity <= 0) return;
  for (const raw of cost) {
    const token = raw.trim().toUpperCase();
    if (!token) continue;
    if (PIP_COLOR_SET.has(token)) {
      counts[token as ManaPipColor] += quantity;
      continue;
    }
    if (!token.includes("/")) continue;
    const colorParts = token
      .split("/")
      .filter((part) => PIP_COLOR_SET.has(part)) as ManaPipColor[];
    if (colorParts.length === 0) continue;
    const weight = quantity / colorParts.length;
    for (const color of colorParts) {
      counts[color] += weight;
    }
  }
}

/** Formats a pip count cleanly (integer when whole, 1 decimal for 0.5 hybrid splits). */
export function formatPipCount(count: number): string {
  const rounded = Math.round(count * 10) / 10;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(1);
}

/** Computes mana curve buckets, average MV, type totals, and WUBRG/C pip shares. */
export function computeManaCurve(
  entries: readonly ManaCurveEntryInput[],
): ManaCurveSummary {
  const buckets: {
    index: ManaCurveBucketIndex;
    label: (typeof MANA_CURVE_BUCKET_LABELS)[number];
    creatures: number;
    nonCreatures: number;
    total: number;
  }[] = MANA_CURVE_BUCKET_LABELS.map((label, idx) => ({
    index: idx as ManaCurveBucketIndex,
    label,
    creatures: 0,
    nonCreatures: 0,
    total: 0,
  }));

  const pipCounts: Record<ManaPipColor, number> = {
    W: 0,
    U: 0,
    B: 0,
    R: 0,
    G: 0,
    C: 0,
  };

  let totalCards = 0;
  let creatureCount = 0;
  let nonCreatureCount = 0;
  let landCount = 0;
  let knownSpellCount = 0;
  let manaValueSum = 0;

  for (const entry of entries) {
    const qty = parseCurveQuantity(entry.quantity);
    if (qty <= 0) continue;
    totalCards += qty;

    if (isLandEntry(entry.subLabel)) {
      landCount += qty;
      continue;
    }

    const creature = isCreatureEntry(entry.subLabel);
    if (creature) creatureCount += qty;
    else nonCreatureCount += qty;

    const mv = resolveEntryManaValue(entry);
    if (mv !== null) {
      knownSpellCount += qty;
      manaValueSum += mv * qty;
      const bucket = buckets[manaValueToBucketIndex(mv)]!;
      if (creature) bucket.creatures += qty;
      else bucket.nonCreatures += qty;
      bucket.total += qty;
    }

    accumulatePips(entry.cost, qty, pipCounts);
  }

  const spellCount = creatureCount + nonCreatureCount;
  const averageManaValue =
    knownSpellCount > 0 ? manaValueSum / knownSpellCount : null;
  const maxBucketTotal = Math.max(1, ...buckets.map((b) => b.total));

  const totalPips = MANA_PIP_COLORS.reduce(
    (sum, color) => sum + pipCounts[color],
    0,
  );
  const pips: ManaPipStat[] = MANA_PIP_COLORS.filter(
    (color) => pipCounts[color] > 0,
  )
    .map((color) => ({
      color,
      count: pipCounts[color],
      percent:
        totalPips > 0 ? Math.round((pipCounts[color] / totalPips) * 100) : 0,
    }))
    .sort(
      (a, b) =>
        b.count - a.count ||
        MANA_PIP_COLORS.indexOf(a.color) - MANA_PIP_COLORS.indexOf(b.color),
    );

  return {
    buckets,
    totalCards,
    creatureCount,
    nonCreatureCount,
    spellCount,
    landCount,
    knownSpellCount,
    averageManaValue,
    maxBucketTotal,
    pips,
    totalPips,
  };
}
