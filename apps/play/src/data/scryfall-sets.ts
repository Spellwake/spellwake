import { useQuery } from "@tanstack/react-query";

export type ScryfallSetEntry = {
  readonly key: string;
  readonly name: string;
  readonly code: string;
  readonly releasedAt: string;
};

type RawScryfallSet = {
  readonly code?: string;
  readonly name?: string;
  readonly digital?: boolean;
  readonly card_count?: number;
  readonly released_at?: string;
  readonly set_type?: string;
};

const EXCLUDED_SET_TYPES = new Set(["token", "memorabilia", "minigame"]);

async function fetchScryfallPaperSets(
  signal?: AbortSignal,
): Promise<readonly ScryfallSetEntry[]> {
  const response = await fetch("https://api.scryfall.com/sets", {
    signal: signal ?? null,
    headers: { Accept: "application/json" },
  });
  if (!response.ok) return [];
  const payload = (await response.json()) as {
    readonly data?: readonly RawScryfallSet[];
  };
  return (payload.data ?? [])
    .filter(
      (entry): entry is RawScryfallSet & { readonly code: string; readonly name: string } =>
        typeof entry.code === "string" &&
        typeof entry.name === "string" &&
        !entry.digital &&
        (entry.card_count ?? 0) > 0 &&
        !EXCLUDED_SET_TYPES.has(entry.set_type ?? ""),
    )
    .sort((a, b) => (b.released_at ?? "").localeCompare(a.released_at ?? ""))
    .map((entry) => {
      const code = entry.code.toUpperCase();
      return {
        key: code,
        name: entry.name,
        code,
        releasedAt: entry.released_at ?? "",
      };
    });
}

/**
 * Dynamically loads all paper Magic: The Gathering sets from Scryfall
 * (`https://api.scryfall.com/sets`), cached for the session so filter pickers
 * cover the full Magic catalog instead of only locally loaded listings.
 */
export function useScryfallSets(): readonly ScryfallSetEntry[] {
  const query = useQuery({
    queryKey: ["scryfall-paper-sets"],
    queryFn: ({ signal }) => fetchScryfallPaperSets(signal),
    staleTime: 1000 * 60 * 60,
    gcTime: 1000 * 60 * 60,
    retry: false,
  });
  return query.data ?? [];
}
