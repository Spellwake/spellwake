import { useCallback, useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import type { BuyOrderTarget } from "../routes/market/BuyOrderDialog";

const DEBOUNCE_MS = 250;
const HOT_CATALOG_QUERY = "game:paper -is:digital -t:basic";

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

type CatalogPage = {
  readonly items: readonly BuyOrderTarget[];
  readonly nextUrl: string | null;
};

function toBuyOrderTargets(cards: readonly ScryfallCard[]): BuyOrderTarget[] {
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
    results.push({
      assetId: `scryfall:${card.id}:nonfoil`,
      thumbUrl,
      item: {
        kind: "card",
        cardId: card.id,
        name: card.name,
        setName: card.set_name ?? (card.set?.toUpperCase() ?? "MTG"),
        setCode: card.set ? card.set.toUpperCase() : null,
        number: card.collector_number ?? null,
        finish: "Nonfoil",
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
  return results;
}

async function fetchCatalogPage(
  query: string,
  nextUrl: string | null,
  signal: AbortSignal,
): Promise<CatalogPage> {
  const q = query.length > 0 ? `${query} game:paper -is:digital` : HOT_CATALOG_QUERY;
  const url =
    nextUrl ??
    `https://api.scryfall.com/cards/search?q=${encodeURIComponent(q)}&order=edhrec`;
  const response = await fetch(url, {
    signal,
    headers: { Accept: "application/json" },
  });
  if (response.status === 404) return { items: [], nextUrl: null };
  if (!response.ok) {
    throw new Error(`Scryfall catalog search failed (${response.status})`);
  }
  const payload = (await response.json()) as ScryfallSearchPayload;
  return {
    items: toBuyOrderTargets(payload.data ?? []),
    nextUrl: payload.has_more && payload.next_page ? payload.next_page : null,
  };
}

/**
 * Infinite-scroll Magic: The Gathering catalog search ordered by EDHREC
 * popularity ("What's Hot"), matching the profile picture artwork picker so
 * players can place a buy order on any card in Magic — even ones with 0 active
 * market listings.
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
    const timer = window.setTimeout(() => setDebounced(trimmed), DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [trimmed]);

  const search = useInfiniteQuery({
    queryKey: ["scryfall-market-catalog-hot-edhrec", debounced],
    enabled,
    initialPageParam: null as string | null,
    queryFn: ({ pageParam, signal }) =>
      fetchCatalogPage(debounced, pageParam, signal),
    getNextPageParam: (lastPage) => lastPage.nextUrl,
    staleTime: 1000 * 60 * 30,
    retry: false,
  });

  const results = useMemo(() => {
    const pages = search.data?.pages;
    if (!pages || pages.length === 0) return [];
    const seen = new Set<string>();
    const combined: BuyOrderTarget[] = [];
    for (const page of pages) {
      for (const item of page.items) {
        if (seen.has(item.assetId)) continue;
        seen.add(item.assetId);
        combined.push(item);
      }
    }
    return combined;
  }, [search.data]);

  const { hasNextPage, isFetchingNextPage, fetchNextPage } = search;
  const loadMore = useCallback(() => {
    if (!hasNextPage || isFetchingNextPage) return;
    void fetchNextPage();
  }, [hasNextPage, isFetchingNextPage, fetchNextPage]);

  if (!enabled) {
    return { state: "idle", results: [], loadMore: null, isLoadingMore: false };
  }
  if (search.isError && results.length === 0) {
    return { state: "failed", results: [], loadMore: null, isLoadingMore: false };
  }
  if (search.isPending) {
    return { state: "loading", results: [], loadMore: null, isLoadingMore: false };
  }
  return {
    state: "ready",
    results,
    loadMore: hasNextPage ? loadMore : null,
    isLoadingMore: isFetchingNextPage,
  };
}
