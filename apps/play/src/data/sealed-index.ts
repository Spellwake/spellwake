import { useQuery } from "@tanstack/react-query";
import type { SealedCatalogIndexEntry } from "@spellwake/sealed-products";

export type FullMtgSealedIndexPayload = {
  generatedAt: string;
  source: string;
  totalSets: number;
  setsWithSealedProducts: number;
  totalProducts: number;
  products: readonly SealedCatalogIndexEntry[];
};

let cachedPromise: Promise<FullMtgSealedIndexPayload | null> | null = null;

/**
 * Fetch the compiled full-history MTGJSON v5 sealed product index (all 4,367+
 * real Magic sealed products across all 353+ sets from 1993 Alpha through 2026).
 */
export function fetchFullMtgSealedIndex(): Promise<FullMtgSealedIndexPayload | null> {
  if (cachedPromise) return cachedPromise;
  const base =
    typeof import.meta !== "undefined" && import.meta.env?.BASE_URL
      ? import.meta.env.BASE_URL
      : "/";
  const url = `${base}data/all-mtg-sealed-index.json`;
  cachedPromise = fetch(url)
    .then(async (res) => {
      if (!res.ok) return null;
      return (await res.json()) as FullMtgSealedIndexPayload;
    })
    .catch(() => null);
  return cachedPromise;
}

export function useFullMtgSealedIndex(enabled = true) {
  return useQuery({
    queryKey: ["full-mtg-sealed-index-v1"],
    enabled,
    staleTime: Infinity,
    gcTime: Infinity,
    queryFn: fetchFullMtgSealedIndex,
  });
}
