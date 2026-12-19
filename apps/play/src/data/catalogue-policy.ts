import policy from "../../../../crates/contracts/catalogue-policy.v1.json";

const INCLUDED_MEMORABILIA = new Set(
  policy.includedCollectorMemorabiliaSetCodes.map((c) => c.toLowerCase()),
);
const IN_GAME_SET_CODES = new Set(
  [
    ...policy.inGameOnly.planechaseSetCodes,
    ...policy.inGameOnly.archenemySetCodes,
    ...policy.inGameOnly.pveChallengeSetCodes,
  ].map((c) => c.toLowerCase()),
);
const IN_GAME_SET_TYPES = new Set(
  [
    ...policy.inGameOnly.tokenSetTypes,
    ...policy.inGameOnly.planechaseSetTypes,
    ...policy.inGameOnly.archenemySetTypes,
  ].map((t) => t.toLowerCase()),
);
const NON_COLLECTIBLE_SET_CODES = new Set([
  ...policy.excluded.setCodes.map((c) => c.toLowerCase()),
  ...IN_GAME_SET_CODES,
]);
const NON_COLLECTIBLE_SET_TYPES = new Set([
  ...policy.excluded.setTypes.map((t) => t.toLowerCase()),
  ...IN_GAME_SET_TYPES,
]);
const NON_COLLECTIBLE_PREFIXES = policy.inGameOnly.tokenSetNamePrefixes.map(
  (p) => p.toLowerCase(),
);
const NON_COLLECTIBLE_SUFFIXES = [
  ...policy.excluded.setNameSuffixes,
  ...policy.inGameOnly.tokenSetNameSuffixes,
].map((s) => s.toLowerCase());
const NON_COLLECTIBLE_LAYOUTS = new Set(
  [
    ...policy.excluded.layouts,
    ...policy.inGameOnly.tokenAndEmblemLayouts,
    ...policy.inGameOnly.planechaseLayouts,
    ...policy.inGameOnly.archenemyLayouts,
    "front_card",
  ].map((l) => l.toLowerCase()),
);
const NON_DECK_TYPE_EXACT = new Set([
  "plane",
  "phenomenon",
  "scheme",
  "ongoing scheme",
  "vanguard",
  "emblem",
]);

/**
 * Returns true when a card or printing is an in-game-only or non-collectible
 * layout/type (Planechase planes & phenomena, Archenemy schemes, Vanguard,
 * tokens, emblems, art series, Jumpstart front cards) that must never appear
 * in Deck Builder or Cube Builder search.
 */
export function isExcludedCatalogueCard(card: {
  layout?: string | null | undefined;
  typeLine?: string | null | undefined;
}): boolean {
  const layout = card.layout?.trim().toLowerCase() ?? "";
  if (layout && NON_COLLECTIBLE_LAYOUTS.has(layout)) return true;
  const type = card.typeLine?.trim().toLowerCase() ?? "";
  if (!type) return false;
  if (
    type.startsWith("token ") ||
    type.startsWith("plane —") ||
    type.startsWith("plane -") ||
    NON_DECK_TYPE_EXACT.has(type)
  ) {
    return true;
  }
  return false;
}

/**
 * Canonical collectible-set check derived directly from
 * `crates/contracts/catalogue-policy.v1.json`. Automatically categorizes
 * future sets by `set_type`, `digital`, and naming rules without manual edits.
 */
export function isCollectibleCatalogueSet(set: {
  code?: string | null | undefined;
  name: string;
  setType?: string | null | undefined;
  digital?: boolean | undefined;
}): boolean {
  if (policy.excludeDigital && set.digital) return false;
  const code = set.code?.trim().toLowerCase() ?? "";
  const name = set.name.trim().toLowerCase();
  const setType = set.setType?.trim().toLowerCase() ?? "";

  if (code && NON_COLLECTIBLE_SET_CODES.has(code)) return false;
  if (NON_COLLECTIBLE_PREFIXES.some((prefix) => name.startsWith(prefix)))
    return false;
  if (NON_COLLECTIBLE_SUFFIXES.some((suffix) => name.endsWith(suffix)))
    return false;
  if (setType === "memorabilia") {
    return code.length > 0 && INCLUDED_MEMORABILIA.has(code);
  }
  if (setType && NON_COLLECTIBLE_SET_TYPES.has(setType)) return false;
  return true;
}

/** Scryfall query clauses derived directly from `crates/contracts/catalogue-policy.v1.json`. */
export const CANONICAL_SCRYFALL_EXCLUSION_FILTER = [
  "-is:token",
  "-is:art_series",
  "-is:minigame",
  "-layout:planar",
  "-layout:scheme",
  "-layout:vanguard",
  "-layout:emblem",
  ...[...NON_COLLECTIBLE_SET_CODES].sort().map((code) => `-set:${code}`),
].join(" ");
