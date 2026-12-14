/**
 * Canonical classification of Spellwake formats into Constructed vs. Limited.
 *
 * Draft and Sealed exist in `/v1/formats` for the ranking/standings system and
 * limited events, but deck builders, deck shelves, card filters, and constructed
 * lobbies must only offer constructed formats.
 */

export type FormatScope = "all" | "constructed" | "limited";

/**
 * Authoritative paper-true constructed format catalog, sorted alphabetically.
 * Excludes limited formats (Draft, Sealed) and Arena-only digital formats
 * (Alchemy, Historic, Timeless, Brawl).
 */
export const CONSTRUCTED_FORMAT_NAMES = [
  "Canadian Highlander",
  "Commander",
  "Crucible",
  "Duel Commander",
  "Legacy",
  "Modern",
  "Oathbreaker",
  "Old School 93/94",
  "Pauper",
  "Pauper Commander",
  "Penny Dreadful",
  "Pioneer",
  "Pre-FIRE Modern",
  "PreDH",
  "Premodern",
  "Standard",
  "Tiny Leaders Reborn",
  "Vintage",
] as const;

const FORMAT_ALIASES: Readonly<Record<string, string>> = {
  "canadian highlander": "canlander",
  commander: "edh",
  crucible: "rotating standard block",
  "duel commander": "duel edh 1v1",
  "pauper commander": "pedh pauper edh",
  "old school 93/94": "oldschool 9394",
};

/** Keep both name-based filters and ID-based pickers searchable by common format names. */
export function formatOption(label: string, value = label) {
  return { value, label, keywords: FORMAT_ALIASES[label.toLowerCase()] ?? "" };
}

const LIMITED_FORMAT_PATTERN = /\b(draft|sealed|limited|cube)\b/i;
const EXCLUDED_DIGITAL_FORMAT_PATTERN =
  /^(alchemy|historic|timeless|brawl|standardbrawl)$/i;

type FormatLike = string | { readonly name: string; readonly key?: string };

function formatNameOf(format: FormatLike): string {
  return typeof format === "string" ? format : format.name;
}

/** True for limited formats (Draft, Sealed, Limited, Cube). */
export function isLimitedFormat(format: FormatLike): boolean {
  const name = formatNameOf(format).trim();
  const key = typeof format === "string" ? "" : (format.key ?? "").trim();
  return (
    LIMITED_FORMAT_PATTERN.test(name) ||
    (key !== "" && LIMITED_FORMAT_PATTERN.test(key))
  );
}

/** True for Arena-only digital formats excluded under Spellwake's paper-true policy. */
export function isExcludedDigitalFormat(format: FormatLike): boolean {
  const name = formatNameOf(format).trim();
  const key = typeof format === "string" ? "" : (format.key ?? "").trim();
  return (
    EXCLUDED_DIGITAL_FORMAT_PATTERN.test(name) ||
    (key !== "" && EXCLUDED_DIGITAL_FORMAT_PATTERN.test(key))
  );
}

/** True for paper-true constructed formats (excludes Limited and Arena-only digital formats). */
export function isConstructedFormat(format: FormatLike): boolean {
  return !isLimitedFormat(format) && !isExcludedDigitalFormat(format);
}

/** Filters a list of formats according to the requested scope ("all", "constructed", or "limited"). */
export function filterFormatsByScope<T extends FormatLike>(
  formats: readonly T[],
  scope: FormatScope,
): T[] {
  if (scope === "constructed") {
    return formats.filter((format) => isConstructedFormat(format));
  }
  if (scope === "limited") {
    return formats.filter((format) => isLimitedFormat(format));
  }
  return formats.filter((format) => !isExcludedDigitalFormat(format));
}
