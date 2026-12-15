import { CANONICAL_SCRYFALL_EXCLUSION_FILTER } from "./catalogue-policy";

const ELIGIBLE_SET_TYPES = new Set([
  "expansion",
  "core",
  "masters",
  "draft_innovation",
]);

/**
 * Non-product Scryfall sets excluded from catalog search, derived directly
 * from `crates/contracts/catalogue-policy.v1.json`.
 */
export const EXCLUDED_NON_PRODUCT_SCRYFALL_FILTER =
  CANONICAL_SCRYFALL_EXCLUSION_FILTER;

/** Paper Magic cards excluding digital-only releases, basic lands, and non-product inserts. */
export const DEFAULT_CATALOG_FILTER = `game:paper -is:digital -t:basic ${EXCLUDED_NON_PRODUCT_SCRYFALL_FILTER}`;

type ScryfallSet = {
  readonly code?: string;
  readonly set_type?: string;
  readonly digital?: boolean;
  readonly card_count?: number;
  readonly released_at?: string;
};

type ScryfallSetsPayload = {
  readonly data?: readonly ScryfallSet[];
};

let releasedSetsPromise: Promise<readonly string[]> | null = null;

/**
 * Resolves all released paper Magic sets ordered from newest release to oldest
 * once per session, so default catalog browsing chunks chronologically by set
 * and sorts each set's cards by price descending (`order=usd&dir=desc`).
 */
export function resolveReleasedSetCodes(): Promise<readonly string[]> {
  if (releasedSetsPromise) return releasedSetsPromise;
  releasedSetsPromise = (async (): Promise<readonly string[]> => {
    try {
      const response = await fetch("https://api.scryfall.com/sets", {
        headers: { Accept: "application/json" },
      });
      if (!response.ok) return [];
      const payload = (await response.json()) as ScryfallSetsPayload;
      const today = new Date().toISOString().slice(0, 10);
      return (payload.data ?? [])
        .filter(
          (
            entry,
          ): entry is ScryfallSet & {
            readonly code: string;
            readonly released_at: string;
          } =>
            typeof entry.code === "string" &&
            !entry.digital &&
            typeof entry.set_type === "string" &&
            ELIGIBLE_SET_TYPES.has(entry.set_type) &&
            (entry.card_count ?? 0) >= 80 &&
            typeof entry.released_at === "string" &&
            entry.released_at <= today,
        )
        .sort((a, b) => b.released_at.localeCompare(a.released_at))
        .map((entry) => entry.code);
    } catch {
      return [];
    }
  })();
  void releasedSetsPromise.then((codes) => {
    if (codes.length === 0) releasedSetsPromise = null;
  });
  return releasedSetsPromise;
}
