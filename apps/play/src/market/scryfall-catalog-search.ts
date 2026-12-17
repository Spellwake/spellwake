import { useCallback, useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import type { CardMetadata } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { scryfallImage } from "../data/scryfall-images";
import {
  formatPrintingTreatment,
  parseCardTreatment,
  type FoilFinishId,
} from "../cosmetics/card-foils";
import type { BuyOrderTarget } from "../routes/market/BuyOrderDialog";

const DEBOUNCE_MS = 220;
const PAGE_LIMIT = 60;

type CatalogPage = {
  readonly items: readonly BuyOrderTarget[];
  readonly nextCursor: string | null;
};

type FinishMatchKind = "any" | "nonfoil" | "foil-any" | FoilFinishId;

type TreatmentRule = {
  readonly pattern: RegExp;
  readonly finishMatch?: FinishMatchKind;
};

/**
 * Natural treatment and foil phrases users type in Market Buy search.
 * Ordered longest-phrase first so "galaxy foil" matches before "foil".
 */
const TREATMENT_RULES: readonly TreatmentRule[] = [
  { pattern: /\bdouble\s+rainbow(?:\s+foil)?\b/i, finishMatch: "double_rainbow" },
  { pattern: /\boil\s+slick(?:\s+raised)?(?:\s+foil)?\b/i, finishMatch: "oil_slick" },
  { pattern: /\bfirst[- ]place(?:\s+gold)?(?:\s+foil)?\b/i, finishMatch: "first_place" },
  { pattern: /\bsilver\s+scroll(?:\s+foil)?\b/i, finishMatch: "silver_scroll" },
  { pattern: /\bneon\s+ink(?:\s+foil)?\b/i, finishMatch: "neon_ink" },
  { pattern: /\bfractured?\s+foil\b/i, finishMatch: "fractured" },
  { pattern: /\bgalaxy\s+foil\b/i, finishMatch: "galaxy" },
  { pattern: /\bsurge\s+foil\b/i, finishMatch: "surge" },
  { pattern: /\bhalo\s+foil\b/i, finishMatch: "halo" },
  { pattern: /\bgilded\s+foil\b/i, finishMatch: "gilded" },
  { pattern: /\bconfetti\s+foil\b/i, finishMatch: "confetti" },
  { pattern: /\btextured\s+foil\b/i, finishMatch: "textured" },
  { pattern: /\braised\s+foil\b/i, finishMatch: "raised_foil" },
  { pattern: /\bripple\s+foil\b/i, finishMatch: "ripple" },
  { pattern: /\bmana\s+foil\b/i, finishMatch: "pattern_foil" },
  { pattern: /\bstep\s+and\s+compleat(?:\s+foil)?\b/i, finishMatch: "pattern_foil" },
  { pattern: /\betched(?:\s+foil)?\b/i, finishMatch: "etched" },
  { pattern: /\bserialized\b/i, finishMatch: "double_rainbow" },
  { pattern: /\bnon[- ]?foil\b/i, finishMatch: "nonfoil" },
  { pattern: /\bfoil\b/i, finishMatch: "foil-any" },
];

function splitTreatmentQuery(rawQuery: string): {
  searchText: string;
  finishMatch: FinishMatchKind;
} {
  let working = rawQuery.trim();
  let finishMatch: FinishMatchKind = "any";

  for (const rule of TREATMENT_RULES) {
    if (rule.pattern.test(working)) {
      working = working.replace(rule.pattern, " ").replace(/\s+/g, " ").trim();
      if (rule.finishMatch && finishMatch === "any") {
        finishMatch = rule.finishMatch;
      }
    }
  }

  return { searchText: working, finishMatch };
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

function stripScryfallPrefix(ref: string): string {
  return ref.startsWith("scryfall:") ? ref.slice("scryfall:".length) : ref;
}

function toBuyOrderTargets(
  cards: readonly CardMetadata[],
  finishMatch: FinishMatchKind = "any",
): BuyOrderTarget[] {
  const results: BuyOrderTarget[] = [];
  for (const card of cards) {
    const finishKey = card.finish.trim().toLowerCase() || "nonfoil";
    const finishId: FoilFinishId =
      finishKey === "nonfoil"
        ? "nonfoil"
        : parseCardTreatment(finishKey, null).finish;
    if (!matchesFinishFilter(finishId, finishMatch)) continue;

    const faceUrl =
      card.imageUrl ?? scryfallImage(card.externalPrintingRef, "normal");
    if (!faceUrl) continue;
    const thumbUrl = faceUrl;

    const fullFinishLabel = formatPrintingTreatment({
      finish: finishKey,
    });
    const rawScryfallId = stripScryfallPrefix(card.externalPrintingRef);

    results.push({
      assetId: `scryfall:${rawScryfallId}:${finishKey}`,
      thumbUrl,
      item: {
        kind: "card",
        cardId: card.definitionId,
        name: card.name,
        ...(card.flavorName ? { flavorName: card.flavorName } : {}),
        setName: card.setName || card.setCode.toUpperCase() || "MTG",
        setCode: card.setCode ? card.setCode.toUpperCase() : null,
        number: null,
        finish: fullFinishLabel,
        promoTypes: null,
        layout: card.layout ?? null,
        rarity:
          card.rarity === "common" ||
          card.rarity === "uncommon" ||
          card.rarity === "rare" ||
          card.rarity === "mythic"
            ? card.rarity
            : null,
        faceUrl,
        artUrl: null,
        type: null,
        rules: null,
        manaValue: null,
        colors: null,
        identity: null,
        legality: card.legalities ?? null,
      },
      referenceUnitPrice: null,
    });
  }
  return results;
}

/**
 * Infinite-scroll Market catalog search backed strictly by Spellwake's
 * canonical Postgres printing catalogue (`/v1/catalogue/cards`), expanding
 * every exact printing and finish.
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
  const { state: accountState, services } = useAccount();
  const owner =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration"
      ? accountState.session
      : null;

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

  const { searchText, finishMatch } = useMemo(
    () => splitTreatmentQuery(debounced),
    [debounced],
  );

  const infinite = useInfiniteQuery({
    queryKey: [
      "spellwake-market-catalog-v1",
      owner?.accountId ?? null,
      services?.api.origin ?? null,
      searchText,
      finishMatch,
    ],
    enabled: enabled && Boolean(owner && services),
    staleTime: 1000 * 60 * 5,
    gcTime: 1000 * 60 * 15,
    retry: false,
    initialPageParam: null as string | null,
    queryFn: async ({ pageParam, signal }): Promise<CatalogPage> => {
      if (!owner || !services) return { items: [], nextCursor: null };
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.searchCardsRich(
        bearer,
        {
          ...(searchText ? { query: searchText } : {}),
          ...(pageParam ? { after: pageParam } : {}),
          limit: PAGE_LIMIT,
        },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Catalogue search failed");
      }
      return {
        items: toBuyOrderTargets(res.data.items, finishMatch),
        nextCursor: res.data.nextCursor,
      };
    },
    getNextPageParam: (lastPage) => lastPage.nextCursor ?? undefined,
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
