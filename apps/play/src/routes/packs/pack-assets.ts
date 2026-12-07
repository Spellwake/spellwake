import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { packStill } from "@spellwake/booster-pack";
import { useScryfallSetsQuery } from "../../data/scryfall-sets";
import { packPrint } from "./pack-palette";

/**
 * The official artwork a wrapper may carry, and the 3D stills of sealed
 * packs. Set symbols load directly from Scryfall's SVG CDN (matching
 * `SetBadge`); nothing is drawn if a symbol is unavailable.
 */

/** Resolved Scryfall set symbol URL and canonical set code. */
export type SetSymbol = {
  isSettled: boolean;
  url: string | null;
  code: string | null;
};

export function scryfallSetSymbolUrl(
  setCode: string | null | undefined,
): string | null {
  const normalized = setCode?.trim().toLowerCase() ?? "";
  if (!normalized || normalized === "mtg" || normalized === "chaos") return null;
  return `https://svgs.scryfall.io/sets/${encodeURIComponent(normalized)}.svg`;
}

export function useSetSymbol(
  setCode: string | null,
  setName?: string,
): SetSymbol {
  const normalizedCode = setCode?.trim().toLowerCase() ?? "";
  const directCode =
    normalizedCode && normalizedCode !== "mtg" && normalizedCode !== "chaos"
      ? normalizedCode
      : null;
  const setsQuery = useScryfallSetsQuery(!directCode);
  if (directCode) {
    return {
      isSettled: true,
      url: scryfallSetSymbolUrl(directCode),
      code: directCode,
    };
  }
  const normalizedName = setName?.trim().toLowerCase() ?? "";
  if (!normalizedName) {
    return { isSettled: true, url: null, code: null };
  }
  const match = setsQuery.data.find(
    (set) =>
      set.name.toLowerCase() === normalizedName ||
      set.name.toLowerCase().startsWith(`${normalizedName}:`),
  );
  const resolvedCode = match ? match.code.toLowerCase() : null;
  return {
    isSettled: !setsQuery.isPending,
    url: scryfallSetSymbolUrl(resolvedCode),
    code: resolvedCode,
  };
}

/** Pixels across a still: the library's widest wrapper at twice its size. */
const STILL_WIDTH = 480;

/**
 * A still of the sealed pack, rendered from the same 3D model as the
 * opening, as pixels for a canvas (never an image file). Null while it
 * renders or where 3D is unavailable, when the drawn wrapper stands in.
 * Stills are kept for the session.
 */
export function usePackStill(
  setName: string,
  product: string,
  symbol: SetSymbol,
  artUrl?: string | null,
  setCode?: string | null,
): ImageBitmap | null {
  const still = useQuery({
    queryKey: [
      "pack-still-v3",
      setName,
      product,
      setCode ?? null,
      artUrl ?? null,
      symbol.url,
      STILL_WIDTH,
    ],
    queryFn: () =>
      packStill(
        packPrint(setName, product, symbol.url, artUrl, setCode),
        STILL_WIDTH,
      ).catch((error: unknown) => {
        console.warn(
          "Showing the drawn wrapper instead of the 3D still.",
          error,
        );
        throw error;
      }),
    enabled: symbol.isSettled,
    retry: false,
    staleTime: Infinity,
    gcTime: Infinity,
  });
  return still.data ?? null;
}

/**
 * Set-level showcase artwork and featured card faces used to dress 3D sealed
 * product models (commander precons, starter kits, Secret Lair drops, boxes,
 * bundles, and booster packs) when the catalog record omits explicit art URLs.
 */
export type SetShowcaseArt = {
  isSettled: boolean;
  artUrl: string | null;
  secondaryArtUrl: string | null;
  commanderCardUrl: string | null;
  dropCardUrls: readonly string[];
};

const EMPTY_SHOWCASE: SetShowcaseArt = {
  isSettled: true,
  artUrl: null,
  secondaryArtUrl: null,
  commanderCardUrl: null,
  dropCardUrls: [],
};

const scryfallImageUrisSchema = z.object({
  art_crop: z.string().optional(),
  normal: z.string().optional(),
});

const scryfallCardSchema = z.object({
  name: z.string().optional(),
  type_line: z.string().optional(),
  image_uris: scryfallImageUrisSchema.optional(),
  card_faces: z
    .array(z.object({ image_uris: scryfallImageUrisSchema.optional() }))
    .optional(),
});

const scryfallSearchSchema = z.object({
  data: z.array(scryfallCardSchema).optional(),
});

const showcaseCache = new Map<string, Promise<SetShowcaseArt>>();
const formatCardCache = new Map<string, Promise<FormatShowcaseCard>>();
const ballotArtCache = new Map<string, Promise<string | null>>();
let scryfallQueue: Promise<unknown> = Promise.resolve();
let lastScryfallFetchAt = 0;
const SCRYFALL_MIN_INTERVAL_MS = 110;

export type FormatShowcaseCard = {
  readonly isSettled: boolean;
  readonly artUrl: string | null;
  readonly faceUrl: string | null;
  readonly name: string | null;
};

const EMPTY_FORMAT_CARD: FormatShowcaseCard = {
  isSettled: true,
  artUrl: null,
  faceUrl: null,
  name: null,
};

function extractCardUris(
  card: z.infer<typeof scryfallCardSchema>,
): { artCrop: string | null; normal: string | null } {
  const face = card.image_uris ?? card.card_faces?.[0]?.image_uris;
  return {
    artCrop: face?.art_crop ?? null,
    normal: face?.normal ?? null,
  };
}

export function enqueueScryfallFetch<T>(task: () => Promise<T>): Promise<T> {
  const next = scryfallQueue.then(async () => {
    const wait = SCRYFALL_MIN_INTERVAL_MS - (Date.now() - lastScryfallFetchAt);
    if (wait > 0) {
      await new Promise((resolve) => setTimeout(resolve, wait));
    }
    lastScryfallFetchAt = Date.now();
    return task();
  });
  scryfallQueue = next.catch(() => undefined);
  return next;
}

const FORMAT_ICONIC_CARD: Record<string, string> = {
  standard: "Elspeth, Storm Slayer",
  modern: "Lightning Bolt",
  "pre-fire-modern": "Snapcaster Mage",
  pioneer: "Thoughtseize",
  pauper: "Counterspell",
  premodern: "Swords to Plowshares",
  legacy: "Force of Will",
  vintage: "Black Lotus",
  commander: "Sol Ring",
  "canadian-highlander": "Ancestral Recall",
  duel: "Demonic Tutor",
  paupercommander: "Gray Merchant of Asphodel",
  oldschool: "Shivan Dragon",
  oathbreaker: "Jace, the Mind Sculptor",
  predh: "Kaalia of the Vast",
  penny: "Dark Ritual",
};

function fetchFormatShowcaseCard(
  scryfallFormat: string,
): Promise<FormatShowcaseCard> {
  const existing = formatCardCache.get(scryfallFormat);
  if (existing) return existing;

  const promise = enqueueScryfallFetch(async (): Promise<FormatShowcaseCard> => {
    const queryCards = async (
      q: string,
      order: "released" | "edhrec" = "released",
    ): Promise<FormatShowcaseCard | null> => {
      const url = `https://api.scryfall.com/cards/search?q=${encodeURIComponent(
        q,
      )}&order=${order}&unique=cards`;
      const response = await fetch(url, {
        headers: { Accept: "application/json" },
      });
      if (response.status === 404) return null;
      if (!response.ok) {
        throw new Error(`Scryfall format search failed (${response.status})`);
      }
      const parsed = scryfallSearchSchema.safeParse(await response.json());
      if (!parsed.success || !parsed.data.data?.length) return null;
      for (const card of parsed.data.data) {
        const { artCrop, normal } = extractCardUris(card);
        if (artCrop || normal) {
          return {
            isSettled: true,
            artUrl: artCrop ?? normal,
            faceUrl: normal ?? artCrop,
            name: card.name ?? null,
          };
        }
      }
      return null;
    };

    const iconicName = FORMAT_ICONIC_CARD[scryfallFormat];
    if (iconicName) {
      const iconic = await queryCards(
        `!"${iconicName}" -is:ub -is:funny -is:digital game:paper`,
        "released",
      );
      if (iconic) return iconic;
    }

    const nonUb = await queryCards(
      `f:${scryfallFormat} -t:basic -is:ub -is:funny -is:digital game:paper`,
      "edhrec",
    );
    if (nonUb) return nonUb;
    const fallback = await queryCards(`f:${scryfallFormat} -t:basic`, "edhrec");
    return fallback ?? EMPTY_FORMAT_CARD;
  }).catch((error: unknown) => {
    // Evict transient failures (429 / network / abort) so retries can recover.
    formatCardCache.delete(scryfallFormat);
    throw error;
  });

  formatCardCache.set(scryfallFormat, promise);
  return promise;
}

/**
 * Resolves an iconic playable card (normal face + art_crop backdrop) for a
 * Constructed format via the rate-limited Scryfall queue with retry on transient errors.
 */
export function useFormatShowcaseCard(
  scryfallFormat: string | null | undefined,
  enabled = true,
): FormatShowcaseCard {
  const normalized = scryfallFormat?.trim().toLowerCase() ?? "";
  const validFormat = /^[a-z0-9_-]{2,32}$/.test(normalized);
  const query = useQuery({
    queryKey: ["format-showcase-card-v2", normalized],
    queryFn: () => fetchFormatShowcaseCard(normalized),
    enabled: enabled && validFormat,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: 2,
    retryDelay: (attempt) => 450 * (attempt + 1),
  });

  if (!validFormat) return EMPTY_FORMAT_CARD;
  if (!enabled) return { ...EMPTY_FORMAT_CARD, isSettled: false };
  if (query.data) return query.data;
  return {
    ...EMPTY_FORMAT_CARD,
    isSettled: !query.isPending,
  };
}

function fetchSetShowcaseArt(code: string): Promise<SetShowcaseArt> {
  const existing = showcaseCache.get(code);
  if (existing) return existing;

  const promise = enqueueScryfallFetch(async (): Promise<SetShowcaseArt> => {
    const url = `https://api.scryfall.com/cards/search?q=${encodeURIComponent(
      `e:${code}`,
    )}&order=edhrec&unique=cards`;
    const response = await fetch(url, {
      headers: { Accept: "application/json" },
    });
    if (response.status === 404) return EMPTY_SHOWCASE;
    if (!response.ok) {
      throw new Error(`Scryfall set search failed (${response.status})`);
    }
    const parsed = scryfallSearchSchema.safeParse(await response.json());
    if (!parsed.success || !parsed.data.data?.length) return EMPTY_SHOWCASE;

    const cards = parsed.data.data;
    const artCrops: string[] = [];
    const normals: string[] = [];
    let commanderCardUrl: string | null = null;

    for (const card of cards) {
      const { artCrop, normal } = extractCardUris(card);
      if (artCrop && artCrops.length < 2 && !artCrops.includes(artCrop)) {
        artCrops.push(artCrop);
      }
      if (normal && normals.length < 5 && !normals.includes(normal)) {
        normals.push(normal);
      }
      if (
        !commanderCardUrl &&
        normal &&
        card.type_line?.includes("Legendary") &&
        card.type_line?.includes("Creature")
      ) {
        commanderCardUrl = normal;
      }
      if (artCrops.length >= 2 && normals.length >= 5 && commanderCardUrl) {
        break;
      }
    }

    return {
      isSettled: true,
      artUrl: artCrops[0] ?? null,
      secondaryArtUrl: artCrops[1] ?? artCrops[0] ?? null,
      commanderCardUrl: commanderCardUrl ?? normals[0] ?? null,
      dropCardUrls: normals,
    };
  }).catch((error: unknown) => {
    // Evict transient failures (429 / network / abort) so retries can recover.
    showcaseCache.delete(code);
    throw error;
  });

  showcaseCache.set(code, promise);
  return promise;
}

/**
 * Resolves real Scryfall key art and showcase card faces for a set code.
 * Cached per set code for the session and rate-limited against Scryfall's API.
 */
/**
 * Fetches ballot card art for a Magic set: the most expensive non-basic land
 * in the set, falling back to the most expensive card in the set when none exists.
 */
function fetchSetBallotArt(code: string): Promise<string | null> {
  const existing = ballotArtCache.get(code);
  if (existing) return existing;

  const promise = enqueueScryfallFetch(async (): Promise<string | null> => {
    const queryFirstArt = async (query: string): Promise<string | null> => {
      try {
        const url = `https://api.scryfall.com/cards/search?q=${encodeURIComponent(
          query,
        )}&order=usd&dir=desc&unique=cards`;
        const response = await fetch(url, {
          headers: { Accept: "application/json" },
        });
        if (!response.ok) return null;
        const parsed = scryfallSearchSchema.safeParse(await response.json());
        if (!parsed.success || !parsed.data.data?.length) return null;
        for (const card of parsed.data.data) {
          const { artCrop } = extractCardUris(card);
          if (artCrop) return artCrop;
        }
        return null;
      } catch {
        return null;
      }
    };

    const landArt = await queryFirstArt(`e:${code} t:land -t:basic`);
    if (landArt) return landArt;
    return queryFirstArt(`e:${code}`);
  });

  ballotArtCache.set(code, promise);
  return promise;
}

/** Lazily loads the iconic non-basic land (or top card) art crop for a ballot set tile. */
export function useSetBallotArt(
  setCode: string | null,
  enabled = true,
): string | null {
  const normalized = setCode?.trim().toLowerCase() || null;
  const query = useQuery({
    queryKey: ["set-ballot-art-v1", normalized],
    queryFn: () =>
      normalized ? fetchSetBallotArt(normalized) : Promise.resolve(null),
    enabled: enabled && Boolean(normalized),
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  });
  return query.data ?? null;
}

export function useSetShowcaseArt(
  setCode: string | null | undefined,
  enabled = true,
): SetShowcaseArt {
  const code = setCode?.trim().toLowerCase() ?? "";
  const validCode =
    /^[a-z0-9]{2,6}$/.test(code) && code !== "mtg" && code !== "chaos";
  const query = useQuery({
    queryKey: ["set-showcase-art-v1", code],
    queryFn: () => fetchSetShowcaseArt(code),
    enabled: enabled && validCode,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: 2,
    retryDelay: (attempt) => 450 * (attempt + 1),
  });

  if (!validCode) return EMPTY_SHOWCASE;
  if (!enabled) {
    return { ...EMPTY_SHOWCASE, isSettled: false };
  }
  if (query.data) return query.data;
  return {
    ...EMPTY_SHOWCASE,
    isSettled: !query.isPending,
  };
}
