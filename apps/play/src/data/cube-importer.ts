/**
 * CubeCobra / custom Cube list importer and 40-card Limited deckbuilder helpers
 * (unlimited basic lands, pool bounds, and proportional basic-land suggestions).
 */

export interface CubeImportResult {
  readonly cards: readonly string[];
  readonly totalCount: number;
  readonly duplicateCount: number;
  readonly maxSupportedSeats: number;
  readonly warnings: readonly string[];
  readonly valid: boolean;
}

export const MIN_CUBE_CARDS = 180;
export const MAX_CUBE_CARDS = 1080;
export const CARDS_PER_DRAFT_SEAT = 45;

const ZERO_QTY_RE = /^0[xX]?\s+/;
const LEADING_QTY_RE = /^([1-9]\d*)[xX]?\s+(.+)$/;
const TRAILING_FOIL_OR_TAG_PATTERNS: readonly RegExp[] = [
  /\s+\*(?:F|E|Foil|Etched)\*$/i,
  /\s*\[[^\]]+\]\s*$/,
  /\s*\^[^^]*\^\s*$/,
];
const TRAILING_SET_RE = /\s+\([A-Za-z0-9]{2,6}\)(?:\s+\S+)?$/;
const LEADING_BRACKET_SET_RE = /^\[[A-Za-z0-9]{2,8}(?::[A-Za-z0-9★☆-]+)?\]\s+/;
const TRAILING_FORGE_PIPE_RE = /\|[A-Za-z0-9]{2,8}(?:\|.*)?$/;

function stripCubeLineAnnotations(rawName: string): string {
  let name = rawName.trim().replace(LEADING_BRACKET_SET_RE, "").trim();
  let changed = true;
  while (changed) {
    changed = false;
    for (const pattern of TRAILING_FOIL_OR_TAG_PATTERNS) {
      const next = name.replace(pattern, "").trim();
      if (next !== name) {
        name = next;
        changed = true;
      }
    }
    const withoutPipe = name.replace(TRAILING_FORGE_PIPE_RE, "").trim();
    if (withoutPipe !== name) {
      name = withoutPipe;
      changed = true;
    }
    const withoutSet = name.replace(TRAILING_SET_RE, "").trim();
    if (withoutSet !== name) {
      name = withoutSet;
      changed = true;
    }
  }
  return name;
}

/**
 * Parses a CubeCobra `.txt` / Forge `.dck` / XMage export or plain line-separated card list.
 * Preserves split / DFC / Adventure card names containing ` // `, skips
 * whole-line `#` and `//` comments, Forge `[metadata]` blocks, and explicit `0` quantities,
 * and strips optional leading quantities (`1 `, `1x `), XMage `[SET:123]`, Forge `|SET`,
 * trailing foil/tag markers, and `(SET) 123` annotations.
 */
export function parseCubeCobraList(raw: string): CubeImportResult {
  const cards: string[] = [];
  const seen = new Set<string>();
  let duplicateCount = 0;
  let inMetadata = false;
  let inMaybeboard = false;

  for (const rawLine of raw.split(/\r?\n/)) {
    const trimmed = rawLine.replace(/^\uFEFF/, "").trim();
    if (!trimmed || trimmed.startsWith("//")) {
      continue;
    }
    const forgeSection = /^\[([^\]]+)\]$/.exec(trimmed);
    if (forgeSection) {
      const inner = (forgeSection[1] ?? "").trim().toLowerCase();
      if (inner === "metadata") {
        inMetadata = true;
        continue;
      }
      if (inner === "maybeboard" || inner === "considering") {
        inMetadata = false;
        inMaybeboard = true;
        continue;
      }
      if (
        inner === "main" ||
        inner === "mainboard" ||
        inner === "deck" ||
        inner === "cube" ||
        inner === "commander" ||
        inner === "sideboard"
      ) {
        inMetadata = false;
        inMaybeboard = false;
        continue;
      }
    }
    const headerNorm = trimmed
      .replace(/^#\s*/, "")
      .replace(/:\s*$/, "")
      .trim()
      .toLowerCase();
    if (headerNorm === "maybeboard" || headerNorm === "considering") {
      inMetadata = false;
      inMaybeboard = true;
      continue;
    }
    if (
      headerNorm === "main" ||
      headerNorm === "mainboard" ||
      headerNorm === "cube" ||
      headerNorm === "deck"
    ) {
      inMetadata = false;
      inMaybeboard = false;
      continue;
    }
    if (inMetadata || inMaybeboard || trimmed.startsWith("#")) {
      continue;
    }
    // Strip inline '#' comments only (never split on '//' which is part of MTG split/DFC names).
    const noComment = trimmed.replace(/\s+#.*$/, "").trim();
    if (!noComment || ZERO_QTY_RE.test(noComment)) continue;

    let qty = 1;
    let body = noComment;
    const qtyMatch = LEADING_QTY_RE.exec(noComment);
    if (qtyMatch) {
      qty = Math.min(8, Number.parseInt(qtyMatch[1]!, 10));
      body = qtyMatch[2]!.trim();
    }

    const cleanName = stripCubeLineAnnotations(body);
    if (!cleanName) continue;

    const normalized = cleanName.toLowerCase();
    for (let i = 0; i < qty; i += 1) {
      if (seen.has(normalized)) duplicateCount += 1;
      seen.add(normalized);
      cards.push(cleanName);
    }
  }

  const warnings: string[] = [];
  if (cards.length < MIN_CUBE_CARDS) {
    warnings.push(
      `Cube has ${cards.length} cards; at least ${MIN_CUBE_CARDS} cards are required for a 4-seat draft.`,
    );
  } else if (cards.length > MAX_CUBE_CARDS) {
    warnings.push(
      `Cube has ${cards.length} cards; maximum supported size is ${MAX_CUBE_CARDS} cards.`,
    );
  }
  if (duplicateCount > 0) {
    warnings.push(
      `Cube list includes ${duplicateCount} duplicate card ${duplicateCount === 1 ? "entry" : "entries"}.`,
    );
  }

  const maxSupportedSeats = Math.min(
    8,
    Math.floor(cards.length / CARDS_PER_DRAFT_SEAT),
  );
  return {
    cards,
    totalCount: cards.length,
    duplicateCount,
    maxSupportedSeats,
    warnings,
    valid:
      cards.length >= MIN_CUBE_CARDS &&
      cards.length <= MAX_CUBE_CARDS &&
      maxSupportedSeats >= 2,
  };
}

export const BASIC_LAND_NAMES = [
  "Plains",
  "Island",
  "Swamp",
  "Mountain",
  "Forest",
] as const;

export type BasicLandName = (typeof BASIC_LAND_NAMES)[number];
export type PipColor = "W" | "U" | "B" | "R" | "G";

const COLOR_TO_BASIC: Readonly<Record<PipColor, BasicLandName>> = {
  W: "Plains",
  U: "Island",
  B: "Swamp",
  R: "Mountain",
  G: "Forest",
};

export interface LimitedDeckCard {
  readonly cardId: string;
  readonly name: string;
  readonly quantity: number;
}

export interface LimitedDeckValidation {
  readonly valid: boolean;
  readonly mainCount: number;
  readonly minimumRequired: number;
  readonly errors: readonly string[];
}

export function isLimitedBasicLandName(name: string): boolean {
  const lower = name.trim().toLowerCase();
  return (
    lower === "plains" ||
    lower === "island" ||
    lower === "swamp" ||
    lower === "mountain" ||
    lower === "forest" ||
    lower === "wastes" ||
    lower === "snow-covered plains" ||
    lower === "snow-covered island" ||
    lower === "snow-covered swamp" ||
    lower === "snow-covered mountain" ||
    lower === "snow-covered forest" ||
    lower === "snow-covered wastes"
  );
}

/**
 * Validates a 40-card Limited main deck against the player's drafted/sealed pool.
 * Basic lands are unlimited; every non-basic card must be within pool counts.
 * Fails closed on NaN, negative, or inherited prototype keys.
 */
export function validateLimitedDeckList(
  poolCounts: Readonly<Record<string, number>>,
  mainDeck: readonly LimitedDeckCard[],
  minimumMainCards = 40,
): LimitedDeckValidation {
  const safeMinimum = Number.isFinite(minimumMainCards)
    ? Math.max(1, Math.floor(minimumMainCards))
    : 40;
  let mainCount = 0;
  const nonbasicUsed = new Map<string, { name: string; qty: number }>();

  for (const entry of mainDeck) {
    const qty = Number.isFinite(entry.quantity)
      ? Math.max(0, Math.floor(entry.quantity))
      : 0;
    if (qty === 0) continue;
    mainCount += qty;
    if (!isLimitedBasicLandName(entry.name)) {
      const prev = nonbasicUsed.get(entry.cardId);
      nonbasicUsed.set(entry.cardId, {
        name: entry.name,
        qty: (prev?.qty ?? 0) + qty,
      });
    }
  }

  const errors: string[] = [];
  if (mainCount < safeMinimum) {
    errors.push(
      `Main deck has ${mainCount} cards; Limited decks require at least ${safeMinimum}.`,
    );
  }
  for (const [cardId, info] of nonbasicUsed) {
    const rawAvailable = Object.hasOwn(poolCounts, cardId)
      ? poolCounts[cardId]
      : 0;
    const available =
      typeof rawAvailable === "number" && Number.isFinite(rawAvailable)
        ? Math.max(0, Math.floor(rawAvailable))
        : 0;
    if (info.qty > available) {
      errors.push(
        `${info.name} uses ${info.qty} copies but your Limited pool only has ${available}.`,
      );
    }
  }

  return {
    valid: errors.length === 0,
    mainCount,
    minimumRequired: safeMinimum,
    errors,
  };
}

/**
 * Recommends basic land counts for a 40-card Limited deck (default 17 lands)
 * proportionally to colored mana pips, using largest-remainder rounding so the
 * returned total always equals `targetLands` exactly.
 */
export function suggestLimitedBasicLands(
  pipCounts: Readonly<Partial<Record<PipColor, number>>>,
  targetLands = 17,
): Record<BasicLandName, number> {
  const result: Record<BasicLandName, number> = {
    Plains: 0,
    Island: 0,
    Swamp: 0,
    Mountain: 0,
    Forest: 0,
  };
  const safeTarget = Number.isFinite(targetLands)
    ? Math.max(0, Math.floor(targetLands))
    : 17;
  if (safeTarget === 0) return result;

  const active = (["W", "U", "B", "R", "G"] as const)
    .map((color) => ({
      color,
      basic: COLOR_TO_BASIC[color],
      pips: Number.isFinite(pipCounts[color] ?? 0)
        ? Math.max(0, pipCounts[color] ?? 0)
        : 0,
    }))
    .filter((entry) => entry.pips > 0);

  const totalPips = active.reduce((sum, e) => sum + e.pips, 0);
  if (!Number.isFinite(totalPips) || totalPips <= 0) return result;

  let assigned = 0;
  const remainders = active.map((entry) => {
    const exact = (entry.pips / totalPips) * safeTarget;
    const whole = Math.floor(exact);
    result[entry.basic] = whole;
    assigned += whole;
    return { basic: entry.basic, frac: exact - whole, pips: entry.pips };
  });

  remainders.sort((a, b) => b.frac - a.frac || b.pips - a.pips);
  let remaining = safeTarget - assigned;
  for (let i = 0; i < remainders.length && remaining > 0; i += 1) {
    result[remainders[i]!.basic] += 1;
    remaining -= 1;
  }

  return result;
}
