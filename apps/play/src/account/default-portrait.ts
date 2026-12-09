import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import type { Portrait } from "./account-sources";
import { CENTRED } from "./portrait-crop";

const DEFAULT_PORTRAIT_STORAGE_KEY = "spellwake:default-portrait:v1";
const RANDOM_PORTRAIT_QUERY =
  "is:hires -is:ub -is:funny -is:digital game:paper";

const CachedPortraitSchema = z.object({
  artUrl: z.string().url(),
});

type ScryfallCardFace = {
  readonly image_uris?: {
    readonly art_crop?: string;
  };
};

type ScryfallRandomCard = {
  readonly image_uris?: {
    readonly art_crop?: string;
  };
  readonly card_faces?: readonly ScryfallCardFace[];
};

function readCachedPortrait(): Portrait | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(DEFAULT_PORTRAIT_STORAGE_KEY);
    if (!raw) return null;
    const parsed = CachedPortraitSchema.safeParse(JSON.parse(raw));
    if (!parsed.success) return null;
    return {
      artUrl: parsed.data.artUrl,
      crop: CENTRED,
    };
  } catch {
    return null;
  }
}

function writeCachedPortrait(artUrl: string): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      DEFAULT_PORTRAIT_STORAGE_KEY,
      JSON.stringify({ artUrl }),
    );
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

async function fetchRandomPortrait(
  signal: AbortSignal,
): Promise<Portrait | null> {
  const url = `https://api.scryfall.com/cards/random?q=${encodeURIComponent(RANDOM_PORTRAIT_QUERY)}`;
  const response = await fetch(url, {
    signal,
    headers: { Accept: "application/json" },
  });
  if (!response.ok) {
    throw new Error(`Scryfall random portrait failed (${response.status})`);
  }
  const card = (await response.json()) as ScryfallRandomCard;
  const artUrl =
    card.image_uris?.art_crop ??
    card.card_faces?.find((face) => face.image_uris?.art_crop)?.image_uris
      ?.art_crop ??
    null;
  if (!artUrl) return null;
  writeCachedPortrait(artUrl);
  return {
    artUrl,
    crop: CENTRED,
  };
}

/**
 * Provides a persistent random Magic: The Gathering card artwork as a default
 * profile portrait when a player has not chosen custom artwork yet.
 */
export function useDefaultPortraitArt(enabled: boolean): Portrait | null {
  const cached = readCachedPortrait();
  const query = useQuery({
    queryKey: ["scryfall-default-portrait"],
    queryFn: ({ signal }) => fetchRandomPortrait(signal),
    enabled: enabled && cached === null,
    initialData: cached ?? undefined,
    staleTime: Infinity,
    gcTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: 1,
  });
  return enabled ? (query.data ?? cached) : null;
}
