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
  ...[...NON_COLLECTIBLE_SET_CODES].sort().map((code) => `-set:${code}`),
].join(" ");
