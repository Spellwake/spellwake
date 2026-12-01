import { useCallback, useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import type { ArtChoice } from "./account-sources";

const DEBOUNCE_MS = 250;
const FALLBACK_FEATURED_QUERY = "game:paper -is:digital -t:basic";

type ScryfallCardFace = {
  readonly name?: string;
  readonly artist?: string;
  readonly image_uris?: {
    readonly art_crop?: string;
  };
};

type ScryfallCard = {
  readonly id: string;
  readonly name: string;
  readonly artist?: string;
  readonly image_uris?: {
    readonly art_crop?: string;
  };
  readonly card_faces?: readonly ScryfallCardFace[];
};

type ScryfallSearchPayload = {
  readonly data?: readonly ScryfallCard[];
  readonly has_more?: boolean;
  readonly next_page?: string;
};

type ArtPageParam = { readonly kind: "search"; readonly nextUrl?: string };

type ArtPageResult = {
  readonly items: readonly ArtChoice[];
  readonly nextParam: ArtPageParam | null;
};

function extractArtChoices(cards: readonly ScryfallCard[]): ArtChoice[] {
  const seen = new Set<string>();
  const choices: ArtChoice[] = [];
  for (const card of cards) {
    const directUrl = card.image_uris?.art_crop;
    if (directUrl && !seen.has(directUrl)) {
      seen.add(directUrl);
      choices.push({
        id: card.id,
        name: card.name,
        artist: card.artist ?? null,
        artUrl: directUrl,
      });
      continue;
    }
    const face = card.card_faces?.find((entry) => entry.image_uris?.art_crop);
    const faceUrl = face?.image_uris?.art_crop;
    if (faceUrl && !seen.has(faceUrl)) {
      seen.add(faceUrl);
      choices.push({
        id: card.id,
        name: face?.name ?? card.name,
        artist: face?.artist ?? card.artist ?? null,
        artUrl: faceUrl,
      });
    }
  }
  return choices;
}

async function fetchScryfallArtPage(
  query: string,
  pageParam: ArtPageParam,
  signal: AbortSignal,
): Promise<ArtPageResult> {
  // Unified "What's Hot" (EDHREC popularity rank) ordering for both default
  // infinite-scroll browsing and typed search across the entire Magic catalog.
  const url =
    pageParam.nextUrl ??
    `https://api.scryfall.com/cards/search?q=${encodeURIComponent(query || FALLBACK_FEATURED_QUERY)}&unique=art&order=edhrec`;
  const response = await fetch(url, {
    signal,
    headers: { Accept: "application/json" },
  });
  if (response.status === 404) return { items: [], nextParam: null };
  if (!response.ok) {
    throw new Error(`Scryfall art search failed (${response.status})`);
  }
  const payload = (await response.json()) as ScryfallSearchPayload;
  return {
    items: extractArtChoices(payload.data ?? []),
    nextParam:
      payload.has_more && payload.next_page
        ? { kind: "search", nextUrl: payload.next_page }
        : null,
  };
}

/**
 * Paginated live Scryfall artwork search returning `art_crop` images from the
 * entire Magic: The Gathering catalog, ordered consistently by EDHREC
 * popularity ("What's Hot") to match the Market catalog picker.
 */
export function useScryfallArtSearch(query: string): {
  readonly state: "loading" | "ready" | "failed";
  readonly results: readonly ArtChoice[];
  readonly loadMore: (() => void) | null;
  readonly isLoadingMore: boolean;
} {
  const trimmed = query.trim();
  const [debounced, setDebounced] = useState(trimmed);

  useEffect(() => {
    const timer = window.setTimeout(() => setDebounced(trimmed), DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [trimmed]);

  const initialPageParam: ArtPageParam = { kind: "search" };

  const search = useInfiniteQuery({
    queryKey: ["scryfall-art-crop-hot-edhrec", debounced],
    initialPageParam,
    queryFn: ({ pageParam, signal }) =>
      fetchScryfallArtPage(debounced, pageParam, signal),
    getNextPageParam: (lastPage) => lastPage.nextParam,
    staleTime: 1000 * 60 * 30,
    retry: false,
  });

  const results = useMemo(() => {
    const pages = search.data?.pages;
    if (!pages || pages.length === 0) return [];
    const seen = new Set<string>();
    const combined: ArtChoice[] = [];
    for (const page of pages) {
      for (const item of page.items) {
        if (seen.has(item.artUrl)) continue;
        seen.add(item.artUrl);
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

  if (search.isError && results.length === 0) {
    return {
      state: "failed",
      results: [],
      loadMore: null,
      isLoadingMore: false,
    };
  }
  if (search.isPending) {
    return {
      state: "loading",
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
