import { useCallback, useEffect, useMemo, useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import type { ArtChoice } from "./account-sources";

const DEBOUNCE_MS = 250;
const FALLBACK_FEATURED_QUERY = "game:paper -is:digital -t:basic";
const ELIGIBLE_SET_TYPES = new Set([
  "expansion",
  "core",
  "masters",
  "draft_innovation",
]);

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

type ArtPageParam =
  | { readonly kind: "set"; readonly setIndex: number; readonly nextUrl?: string }
  | { readonly kind: "search"; readonly nextUrl?: string };

type ArtPageResult = {
  readonly items: readonly ArtChoice[];
  readonly nextParam: ArtPageParam | null;
};

let releasedSetsPromise: Promise<readonly string[]> | null = null;

/**
 * Resolves all released paper Magic sets ordered from newest release to oldest
 * once per session, so default browsing chunks chronologically by set and sorts
 * each set's artworks by price descending.
 */
function resolveReleasedSetCodes(): Promise<readonly string[]> {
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
          (entry): entry is ScryfallSet & { readonly code: string; readonly released_at: string } =>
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
  // Typed search: paginate Scryfall directly across the entire catalog.
  if (query.length > 0 || pageParam.kind === "search") {
    const url =
      pageParam.nextUrl ??
      `https://api.scryfall.com/cards/search?q=${encodeURIComponent(query || FALLBACK_FEATURED_QUERY)}&unique=art&order=${query.length > 0 ? "edhrec" : "released&dir=desc"}`;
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

  // Empty default browse: chunk chronologically by recent sets, sorted by price within each set.
  const sets = await resolveReleasedSetCodes();
  if (sets.length === 0) {
    return fetchScryfallArtPage("", { kind: "search" }, signal);
  }

  const { setIndex, nextUrl } = pageParam;
  const setCode = sets[setIndex];
  if (!setCode) return { items: [], nextParam: null };

  const url =
    nextUrl ??
    `https://api.scryfall.com/cards/search?q=${encodeURIComponent(`set:${setCode} ${FALLBACK_FEATURED_QUERY}`)}&unique=art&order=usd&dir=desc`;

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
    throw new Error(`Scryfall art search failed (${response.status})`);
  }

  const payload = (await response.json()) as ScryfallSearchPayload;
  const items = extractArtChoices(payload.data ?? []);

  let nextParam: ArtPageParam | null = null;
  if (payload.has_more && payload.next_page) {
    nextParam = { kind: "set", setIndex, nextUrl: payload.next_page };
  } else if (setIndex + 1 < sets.length) {
    nextParam = { kind: "set", setIndex: setIndex + 1 };
  }

  return { items, nextParam };
}

/**
 * Paginated live Scryfall artwork search returning `art_crop` images from the
 * entire Magic: The Gathering catalog. An empty query walks chronologically
 * through released sets (newest first), ordering artworks within each set by
 * price descending.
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

  const initialPageParam: ArtPageParam =
    debounced.length > 0
      ? { kind: "search" }
      : { kind: "set", setIndex: 0 };

  const search = useInfiniteQuery({
    queryKey: ["scryfall-art-crop-by-set-price", debounced],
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
