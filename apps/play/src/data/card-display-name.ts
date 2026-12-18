/**
 * Formatting helpers for alternate-name printings (Godzilla / Universes Beyond
 * flavor-name reskins and Universes Within reprints whose printed name differs
 * from the canonical Oracle name).
 */

export type ResolvedCardDisplayName = {
  /** Primary visible title: the printing's alternate name when distinct, else Oracle name. */
  readonly primary: string;
  /** Canonical Oracle name when `primary` is an alternate name; null otherwise. */
  readonly oracleSubtitle: string | null;
  /** Single-line plain text: `"Flavor Name (Oracle Name)"` when distinct, else `"Oracle Name"`. */
  readonly inlineText: string;
};

/**
 * Resolve how a card printing's name should be presented while keeping its
 * canonical Oracle name legible.
 */
export function resolveCardDisplayName(
  oracleName: string,
  flavorName?: string | null,
): ResolvedCardDisplayName {
  const oracle = oracleName.trim();
  const flavor = flavorName?.trim() ?? "";
  if (flavor && flavor.toLowerCase() !== oracle.toLowerCase()) {
    return {
      primary: flavor,
      oracleSubtitle: oracle,
      inlineText: `${flavor} (${oracle})`,
    };
  }
  return {
    primary: oracle,
    oracleSubtitle: null,
    inlineText: oracle,
  };
}
