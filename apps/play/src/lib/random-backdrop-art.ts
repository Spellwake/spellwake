import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import type { BackdropArt } from "./backdrop-art";

const RANDOM_NONBASIC_LAND_QUERY =
  "t:land -t:basic is:hires -is:ub -e:sld -is:funny -is:digital game:paper";

const DAILY_BACKDROP_STORAGE_KEY = "spellwake:daily-backdrop:v1";

const CachedBackdropSchema = z.object({
  date: z.string(),
  art: z.object({
    url: z.string().url(),
    focus: z.object({ x: z.number(), y: z.number() }),
    artist: z.string().nullable(),
  }),
});

type CachedBackdrop = z.infer<typeof CachedBackdropSchema>;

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

function todayDateKey(): string {
  const now = new Date();
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

let cachedBackdropMemory: CachedBackdrop | null | undefined;

function readCachedBackdrop(): CachedBackdrop | null {
  if (cachedBackdropMemory !== undefined) return cachedBackdropMemory;
  if (typeof window === "undefined") return null;
  try {
    const raw = window.localStorage.getItem(DAILY_BACKDROP_STORAGE_KEY);
    if (!raw) {
      cachedBackdropMemory = null;
      return null;
    }
    const parsed = CachedBackdropSchema.safeParse(JSON.parse(raw));
    cachedBackdropMemory = parsed.success ? parsed.data : null;
    return cachedBackdropMemory;
  } catch {
    cachedBackdropMemory = null;
    return null;
  }
}

function writeCachedBackdrop(date: string, art: BackdropArt): void {
  const payload: CachedBackdrop = {
    date,
    art: {
      url: art.url,
      focus: art.focus,
      artist: art.artist ?? null,
    },
  };
  cachedBackdropMemory = payload;
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      DAILY_BACKDROP_STORAGE_KEY,
      JSON.stringify(payload),
    );
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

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
  signal?: AbortSignal,
): Promise<BackdropArt | null> {
  const url = `https://api.scryfall.com/cards/random?q=${encodeURIComponent(RANDOM_NONBASIC_LAND_QUERY)}`;
  try {
    const response = await fetch(url, {
      ...(signal ? { signal } : {}),
      headers: { Accept: "application/json" },
    });
    if (!response.ok) return null;
    const card = (await response.json()) as ScryfallRandomCard;
    const art = extractArt(card);
    if (!art) return null;
    const result: BackdropArt = {
      url: art.url,
      focus: { x: 0.5, y: 0.5 },
      artist: art.artist,
    };
    writeCachedBackdrop(todayDateKey(), result);
    return result;
  } catch {
    return null;
  }
}

/**
 * Eagerly start the first fetch on cold boot (when today's backdrop is not yet
 * cached) so network latency overlaps with React mounting.
 */
const initialCached = readCachedBackdrop();
const isInitialToday = initialCached?.date === todayDateKey();
let coldBootPromise: Promise<BackdropArt | null> | null =
  typeof window !== "undefined" && !isInitialToday
    ? fetchRandomNonbasicBackdrop().catch(() => null)
    : null;

function consumeOrFetchBackdrop(
  signal: AbortSignal,
): Promise<BackdropArt | null> {
  if (coldBootPromise) {
    const pending = coldBootPromise;
    coldBootPromise = null;
    return pending;
  }
  return fetchRandomNonbasicBackdrop(signal);
}

/**
 * Picks a daily high-resolution nonbasic land artwork from Scryfall, cached in
 * localStorage so reloads paint immediately with zero API wait. On a new day,
 * the previous day's cached artwork displays immediately while today's artwork
 * loads and crossfades in.
 */
export function useRandomNonbasicBackdrop(
  enabled: boolean,
): BackdropArt | null {
  const today = todayDateKey();
  const cached = readCachedBackdrop();
  const hasTodaysArt = cached !== null && cached.date === today;

  const query = useQuery({
    queryKey: ["scryfall-daily-nonbasic-backdrop", today],
    queryFn: ({ signal }) => consumeOrFetchBackdrop(signal),
    enabled: enabled && !hasTodaysArt,
    initialData: hasTodaysArt ? cached.art : undefined,
    placeholderData: !hasTodaysArt && cached ? cached.art : undefined,
    staleTime: Infinity,
    gcTime: Infinity,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    retry: 1,
  });
  return query.data ?? (cached?.art ?? null);
}
