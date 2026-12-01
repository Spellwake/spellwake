import { useQuery } from "@tanstack/react-query";
import type { BackdropArt } from "./backdrop-art";

const RANDOM_NONBASIC_LAND_QUERY =
  "t:land -t:basic is:hires -is:ub -is:funny -is:digital -frame:1993 -frame:1997 game:paper";

type ScryfallCardFace = {
  readonly artist?: string;
  readonly image_uris?: {
    readonly art_crop?: string;
  };
};

type ScryfallRandomCard = {
  readonly artist?: string;
  readonly image_uris?: {
    readonly art_crop?: string;
  };
  readonly card_faces?: readonly ScryfallCardFace[];
};

function extractArt(
  card: ScryfallRandomCard,
): { url: string; artist: string | null } | null {
  const directUrl = card.image_uris?.art_crop;
  if (directUrl) {
    return { url: directUrl, artist: card.artist ?? null };
  }
  const face = card.card_faces?.find((entry) => entry.image_uris?.art_crop);
  const faceUrl = face?.image_uris?.art_crop;
  if (!faceUrl) return null;
  return { url: faceUrl, artist: face?.artist ?? card.artist ?? null };
}

async function fetchRandomNonbasicBackdrop(
  signal: AbortSignal,
): Promise<BackdropArt | null> {
  const url = `https://api.scryfall.com/cards/random?q=${encodeURIComponent(RANDOM_NONBASIC_LAND_QUERY)}`;
  const response = await fetch(url, {
    signal,
    headers: { Accept: "application/json" },
  });
  if (!response.ok) {
    throw new Error(`Scryfall random backdrop failed (${response.status})`);
  }
  const card = (await response.json()) as ScryfallRandomCard;
  const art = extractArt(card);
  if (!art) return null;
  return { url: art.url, focus: { x: 0.5, y: 0.5 }, artist: art.artist };
}

/**
 * Picks a random high-resolution nonbasic land artwork from Scryfall once per
 * page load and holds it steady across in-app navigation.
 */
export function useRandomNonbasicBackdrop(
  enabled: boolean,
): BackdropArt | null {
  const query = useQuery({
    queryKey: ["scryfall-random-nonbasic-backdrop"],
    queryFn: ({ signal }) => fetchRandomNonbasicBackdrop(signal),
    enabled,
    staleTime: Infinity,
    gcTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: 1,
  });
  return query.data ?? null;
}
