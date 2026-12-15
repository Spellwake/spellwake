/**
 * Normalizes any dash-like type/subtype separator in a Magic type line
 * (hyphen, double hyphen, en-dash, em-dash, minus sign, figure dash,
 * horizontal bar) into Magic's canonical em-dash (` — `), while preserving
 * hyphens inside subtypes like `Assembly-Worker` or `Power-Plant`.
 */

const CARD_TYPE_WORDS = new Set([
  "creature",
  "artifact",
  "enchantment",
  "land",
  "planeswalker",
  "instant",
  "sorcery",
  "battle",
  "kindred",
  "tribal",
  "dungeon",
  "plane",
  "phenomenon",
  "vanguard",
  "scheme",
  "conspiracy",
]);

/** Matches any Unicode dash/minus separator or repeated ASCII hyphens. */
const UNICODE_OR_DOUBLE_DASH_RE = /\s*(?:[\u2012\u2013\u2014\u2015\u2212]|-{2,})\s*/;

/** Matches a single ASCII hyphen with at least one adjacent space. */
const SPACED_HYPHEN_RE = /(?:\s+-\s*|\s*-\s+)/;

/**
 * Splits a raw type line into `[leftTypes, rightSubtypes | null]`, recognizing
 * em-dashes, en-dashes, minus signs, double hyphens, spaced hyphens, and a
 * single hyphen immediately following a known card type word.
 */
export function splitTypeLine(raw: string): [string, string | null] {
  const trimmed = raw.trim();
  if (!trimmed) return ["", null];

  const unicodeMatch = UNICODE_OR_DOUBLE_DASH_RE.exec(trimmed);
  if (unicodeMatch) {
    const left = trimmed.slice(0, unicodeMatch.index).trim();
    const right = trimmed.slice(unicodeMatch.index + unicodeMatch[0].length).trim();
    return [left, right];
  }

  const spacedMatch = SPACED_HYPHEN_RE.exec(trimmed);
  if (spacedMatch) {
    const left = trimmed.slice(0, spacedMatch.index).trim();
    const right = trimmed.slice(spacedMatch.index + spacedMatch[0].length).trim();
    return [left, right];
  }

  // Handle tight single hyphen right after a card type word, e.g. "Creature-Drake",
  // without touching hyphenated subtypes like "Assembly-Worker".
  const hyphenIndex = trimmed.indexOf("-");
  if (hyphenIndex > 0) {
    const before = trimmed.slice(0, hyphenIndex).trim();
    const lastWord = before.split(/\s+/).pop()?.toLowerCase() ?? "";
    if (CARD_TYPE_WORDS.has(lastWord)) {
      const right = trimmed.slice(hyphenIndex + 1).trim();
      return [before, right];
    }
  }

  return [trimmed, null];
}

/**
 * Formats a type line with Magic's canonical ` — ` separator between
 * supertypes/types and subtypes.
 */
export function normalizeTypeLine(raw: string): string {
  const [left, right] = splitTypeLine(raw);
  if (right === null) return left;
  if (!right) return left;
  if (!left) return right;
  return `${left} \u2014 ${right}`;
}
