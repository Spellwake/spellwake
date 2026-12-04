const ELIGIBLE_SET_TYPES = new Set([
  "expansion",
  "core",
  "masters",
  "draft_innovation",
]);

/**
 * Non-product Scryfall sets excluded from catalog search (tokens, art series,
 * minigames, playtest/Unknown Event/Heroes of the Realm/convention stickers,
 * vanguard). Official Un-sets (ugl/unh/ust/und/unf) and gold-border sealed
 * products (wc97-wc04/ced/cei/30a) remain included.
 */
export const EXCLUDED_NON_PRODUCT_SCRYFALL_FILTER =
  "-is:token -is:art_series -is:minigame -set:unk -set:ounk -set:cmb1 -set:cmb2 -set:da1 -set:sunf -set:punk -set:hho -set:pvan -set:phtr -set:ph17 -set:ph18 -set:ph19 -set:ph20 -set:ph21 -set:ph22 -set:ph23 -set:ptg -set:h17";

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
