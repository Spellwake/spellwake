import { useCallback, useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import {
  DEFAULT_CATALOG_FILTER,
  EXCLUDED_NON_PRODUCT_SCRYFALL_FILTER,
  resolveReleasedSetCodes,
} from "../data/scryfall-default-order";
import {
  formatPrintingTreatment,
  parseCardTreatment,
  type FoilFinishId,
} from "../cosmetics/card-foils";
import type { BuyOrderTarget } from "../routes/market/BuyOrderDialog";

const DEBOUNCE_MS = 250;

type ScryfallCardFace = {
  readonly name?: string;
  readonly image_uris?: {
    readonly normal?: string;
    readonly small?: string;
  };
};

type ScryfallCard = {
  readonly id: string;
  readonly name: string;
  readonly set?: string;
  readonly set_name?: string;
  readonly collector_number?: string;
  readonly finishes?: readonly string[];
  readonly promo_types?: readonly string[];
  readonly frame_effects?: readonly string[];
  readonly border_color?: string;
  readonly full_art?: boolean;
  readonly type_line?: string;
  readonly oracle_text?: string;
  readonly cmc?: number;
  readonly image_uris?: {
    readonly normal?: string;
    readonly small?: string;
    readonly art_crop?: string;
  };
  readonly card_faces?: readonly ScryfallCardFace[];
};

type ScryfallSearchPayload = {
  readonly data?: readonly ScryfallCard[];
  readonly has_more?: boolean;
  readonly next_page?: string;
};

type CatalogPageParam =
  | { readonly kind: "set"; readonly setIndex: number; readonly nextUrl?: string }
  | { readonly kind: "search"; readonly nextUrl?: string };

type CatalogPage = {
  readonly items: readonly BuyOrderTarget[];
  readonly nextParam: CatalogPageParam | null;
};

type FinishMatchKind = "any" | "nonfoil" | "foil-any" | FoilFinishId;

type TreatmentRule = {
  readonly pattern: RegExp;
  readonly scryfallClause: string;
  readonly finishMatch?: FinishMatchKind;
};

/**
 * Natural treatment and foil phrases users type in Market Buy search,
 * translated into Scryfall print filters and Spellwake finish matchers.
 * Ordered longest-phrase first so "galaxy foil" matches before "foil".
 */
const TREATMENT_RULES: readonly TreatmentRule[] = [
  { pattern: /\bdouble\s+rainbow(?:\s+foil)?\b/i, scryfallClause: "is:serialized", finishMatch: "double_rainbow" },
  { pattern: /\boil\s+slick(?:\s+raised)?(?:\s+foil)?\b/i, scryfallClause: "is:oilslick", finishMatch: "oil_slick" },
  { pattern: /\bfirst[- ]place(?:\s+gold)?(?:\s+foil)?\b/i, scryfallClause: "is:firstplacefoil", finishMatch: "first_place" },
  { pattern: /\bsilver\s+scroll(?:\s+foil)?\b/i, scryfallClause: "is:silverfoil", finishMatch: "silver_scroll" },
  { pattern: /\bneon\s+ink(?:\s+foil)?\b/i, scryfallClause: "is:neonink", finishMatch: "neon_ink" },
  { pattern: /\bfractured?\s+foil\b/i, scryfallClause: "is:fracturefoil", finishMatch: "fractured" },
  { pattern: /\bgalaxy\s+foil\b/i, scryfallClause: "is:galaxyfoil", finishMatch: "galaxy" },
  { pattern: /\bsurge\s+foil\b/i, scryfallClause: "is:surgefoil", finishMatch: "surge" },
  { pattern: /\bhalo\s+foil\b/i, scryfallClause: "is:halofoil", finishMatch: "halo" },
  { pattern: /\bgilded\s+foil\b/i, scryfallClause: "is:gilded", finishMatch: "gilded" },
  { pattern: /\bconfetti\s+foil\b/i, scryfallClause: "is:confetti", finishMatch: "confetti" },
  { pattern: /\btextured\s+foil\b/i, scryfallClause: "is:textured", finishMatch: "textured" },
  { pattern: /\braised\s+foil\b/i, scryfallClause: "is:raisedfoil", finishMatch: "raised_foil" },
  { pattern: /\bripple\s+foil\b/i, scryfallClause: "is:ripplefoil", finishMatch: "ripple" },
  { pattern: /\bmana\s+foil\b/i, scryfallClause: "is:manafoil", finishMatch: "pattern_foil" },
  { pattern: /\bstep\s+and\s+compleat(?:\s+foil)?\b/i, scryfallClause: "is:stepandcompleat", finishMatch: "pattern_foil" },
  { pattern: /\betched(?:\s+foil)?\b/i, scryfallClause: "is:etched", finishMatch: "etched" },
  { pattern: /\bserialized\b/i, scryfallClause: "is:serialized", finishMatch: "double_rainbow" },
  { pattern: /\bextended\s+art\b/i, scryfallClause: "is:extendedart" },
  { pattern: /\bfull\s+art\b/i, scryfallClause: "is:fullart" },
  { pattern: /\bborderless\b/i, scryfallClause: "is:borderless" },
  { pattern: /\bshowcase\b/i, scryfallClause: "is:showcase" },
  { pattern: /\bprerelease\b/i, scryfallClause: "is:prerelease" },
  { pattern: /\bpromo\s+pack\b/i, scryfallClause: "is:promopack" },
  { pattern: /\bbuy[- ]a[- ]box\b/i, scryfallClause: "is:buyabox" },
  { pattern: /\bnon[- ]?foil\b/i, scryfallClause: "is:nonfoil", finishMatch: "nonfoil" },
  { pattern: /\bfoil\b/i, scryfallClause: "is:foil", finishMatch: "foil-any" },
];

function splitTreatmentQuery(rawQuery: string): {
  searchText: string;
  clauses: string[];
  finishMatch: FinishMatchKind;
} {
  let working = rawQuery.trim();
  const clauses: string[] = [];
  let finishMatch: FinishMatchKind = "any";

  for (const rule of TREATMENT_RULES) {
    if (rule.pattern.test(working)) {
      working = working.replace(rule.pattern, " ").replace(/\s+/g, " ").trim();
      if (!clauses.includes(rule.scryfallClause)) {
        clauses.push(rule.scryfallClause);
      }
      if (rule.finishMatch && finishMatch === "any") {
        finishMatch = rule.finishMatch;
      }
    }
  }

  return { searchText: working, clauses, finishMatch };
}

function matchesFinishFilter(
  finishId: FoilFinishId,
  filter: FinishMatchKind,
): boolean {
  if (filter === "any") return true;
  if (filter === "nonfoil") return finishId === "nonfoil";
  if (filter === "foil-any") return finishId !== "nonfoil";
  return finishId === filter;
}

function toBuyOrderTargets(
  cards: readonly ScryfallCard[],
  finishMatch: FinishMatchKind = "any",
): BuyOrderTarget[] {
  const results: BuyOrderTarget[] = [];
  for (const card of cards) {
    const faceUrl =
      card.image_uris?.normal ??
      card.card_faces?.find((f) => f.image_uris?.normal)?.image_uris?.normal ??
      null;
    const thumbUrl =
      card.image_uris?.small ??
      card.card_faces?.find((f) => f.image_uris?.small)?.image_uris?.small ??
      faceUrl;
    if (!faceUrl) continue;

    const rawFinishes =
      card.finishes && card.finishes.length > 0 ? card.finishes : ["nonfoil"];

    for (const rawFinish of rawFinishes) {
      const finishKey = rawFinish.toLowerCase();
      const finishId: FoilFinishId =
        finishKey === "nonfoil"
          ? "nonfoil"
          : parseCardTreatment(finishKey, card.promo_types).finish;
      if (!matchesFinishFilter(finishId, finishMatch)) continue;

      const fullFinishLabel = formatPrintingTreatment({
        finish: finishKey,
        promoTypes: card.promo_types ?? null,
        frameEffects: card.frame_effects ?? null,
        borderColor: card.border_color ?? null,
        fullArt: card.full_art ?? null,
      });

      results.push({
        assetId: `scryfall:${card.id}:${finishKey}`,
        thumbUrl,
        item: {
          kind: "card",
          cardId: card.id,
          name: card.name,
          setName: card.set_name ?? (card.set?.toUpperCase() ?? "MTG"),
          setCode: card.set ? card.set.toUpperCase() : null,
          number: card.collector_number ?? null,
          finish: fullFinishLabel,
          promoTypes:
            finishId !== "nonfoil" && card.promo_types?.length
              ? card.promo_types
              : null,
          rarity: null,
          faceUrl,
          artUrl: card.image_uris?.art_crop ?? null,
          type: card.type_line ?? null,
          rules: card.oracle_text ?? null,
          manaValue: typeof card.cmc === "number" ? card.cmc : null,
          colors: null,
          identity: null,
          legality: null,
        },
        referenceUnitPrice: null,
      });
    }
  }
  return results;
}

async function fetchCatalogPage(
  query: string,
  pageParam: CatalogPageParam,
  signal: AbortSignal,
): Promise<CatalogPage> {
  const { searchText, clauses, finishMatch } = splitTreatmentQuery(query);
  if (query.length > 0 || pageParam.kind === "search") {
    const extraClauses = clauses.length > 0 ? ` ${clauses.join(" ")}` : "";
    const q =
      searchText.length > 0
        ? `${searchText}${extraClauses} game:paper -is:digital ${EXCLUDED_NON_PRODUCT_SCRYFALL_FILTER}`
        : `${DEFAULT_CATALOG_FILTER}${extraClauses}`;
    const url =
      pageParam.nextUrl ??
      `https://api.scryfall.com/cards/search?q=${encodeURIComponent(q)}&unique=prints&order=released&dir=desc`;
    const response = await fetch(url, {
      signal,
      headers: { Accept: "application/json" },
    });
    if (response.status === 404) return { items: [], nextParam: null };
    if (!response.ok) {
      throw new Error(`Scryfall catalog search failed (${response.status})`);
    }
    const payload = (await response.json()) as ScryfallSearchPayload;
    return {
      items: toBuyOrderTargets(payload.data ?? [], finishMatch),
      nextParam:
        payload.has_more && payload.next_page
          ? { kind: "search", nextUrl: payload.next_page }
          : null,
    };
  }

  // Default browse: newest released paper sets first, sorted by price descending within each set.
  const sets = await resolveReleasedSetCodes();
  if (sets.length === 0) {
    return fetchCatalogPage("", { kind: "search" }, signal);
  }

  const { setIndex, nextUrl } = pageParam;
  const setCode = sets[setIndex];
  if (!setCode) return { items: [], nextParam: null };

  const url =
    nextUrl ??
    `https://api.scryfall.com/cards/search?q=${encodeURIComponent(`set:${setCode} ${DEFAULT_CATALOG_FILTER}`)}&unique=prints&order=usd&dir=desc`;

  const response = await fetch(url, {
    signal,
    headers: { Accept: "application/json" },
  });

  if (response.status === 404) {
    const nextIndex = setIndex + 1;
    return {
      items: [],
      nextParam:
        nextIndex < sets.length ? { kind: "set", setIndex: nextIndex } : null,
    };
  }
  if (!response.ok) {
    throw new Error(`Scryfall catalog search failed (${response.status})`);
  }

  const payload = (await response.json()) as ScryfallSearchPayload;
  const items = toBuyOrderTargets(payload.data ?? []);

  let nextParam: CatalogPageParam | null = null;
  if (payload.has_more && payload.next_page) {
    nextParam = { kind: "set", setIndex, nextUrl: payload.next_page };
  } else if (setIndex + 1 < sets.length) {
    nextParam = { kind: "set", setIndex: setIndex + 1 };
  }

  return { items, nextParam };
}

/**
 * Infinite-scroll Magic: The Gathering catalog search walking chronologically
 * through released paper sets (newest first, price descending within each set),
 * expanding every printing and exact Spellwake foil/treatment variant.
 */
export function useScryfallCatalogSearch(
  query: string,
  enabled: boolean,
): {
  readonly state: "idle" | "loading" | "ready" | "failed";
  readonly results: readonly BuyOrderTarget[];
  readonly loadMore: (() => void) | null;
  readonly isLoadingMore: boolean;
} {
  const trimmed = query.trim();
  const [debounced, setDebounced] = useState(trimmed);

  useEffect(() => {
    if (!enabled) return;
    if (trimmed.length === 0) {
      setDebounced("");
      return;
    }
    const timer = window.setTimeout(() => setDebounced(trimmed), DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [trimmed, enabled]);

  const initialPageParam: CatalogPageParam =
    debounced.length > 0 ? { kind: "search" } : { kind: "set", setIndex: 0 };

  const infinite = useInfiniteQuery({
    queryKey: ["scryfall-market-catalog-v3", debounced],
    enabled,
    staleTime: 1000 * 60 * 10,
    gcTime: 1000 * 60 * 30,
    retry: false,
    initialPageParam,
    queryFn: ({ pageParam, signal }) =>
      fetchCatalogPage(debounced, pageParam, signal),
    getNextPageParam: (lastPage) => lastPage.nextParam ?? undefined,
  });

  const results = useMemo(() => {
    const pages = infinite.data?.pages ?? [];
    if (pages.length === 0) return [];
    const merged: BuyOrderTarget[] = [];
    const seen = new Set<string>();
    for (const page of pages) {
      for (const item of page.items) {
        if (seen.has(item.assetId)) continue;
        seen.add(item.assetId);
        merged.push(item);
      }
    }
    return merged;
  }, [infinite.data]);

  const { hasNextPage, isFetchingNextPage, fetchNextPage } = infinite;
  const loadMore = useCallback(() => {
    if (hasNextPage && !isFetchingNextPage) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);

  if (!enabled) {
    return { state: "idle", results: [], loadMore: null, isLoadingMore: false };
  }
  if (infinite.isPending && results.length === 0) {
    return {
      state: "loading",
      results: [],
      loadMore: null,
      isLoadingMore: false,
    };
  }
  if (infinite.isError && results.length === 0) {
    return {
      state: "failed",
      results: [],
      loadMore: null,
      isLoadingMore: false,
    };
  }
  return {
    state: "ready",
    results,
    loadMore: hasNextPage ? loadMore : null,
    isLoadingMore: isFetchingNextPage,
  };
}
