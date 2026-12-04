import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { packStill } from "@spellwake/booster-pack";
import { packPrint } from "./pack-palette";

/**
 * The official artwork a wrapper may carry, and the 3D stills of sealed
 * packs. Set symbols are Scryfall's copies of the official symbols,
 * prepared into `sets/` with their provenance; nothing is drawn in place
 * of a symbol that is missing.
 */
const SETS = `${import.meta.env.BASE_URL}sets/`;
const indexSchema = z.array(
  z.object({ code: z.string(), name: z.string(), file: z.string() }),
);

/** Where a set's symbol is known: by its code, else by its name. */
export type SetSymbol = {
  /** False until the symbol index has been read or has failed. */
  isSettled: boolean;
  url: string | null;
};

export function useSetSymbol(
  setCode: string | null,
  setName: string,
): SetSymbol {
  const index = useQuery({
    queryKey: ["set-symbols"],
    queryFn: async () => {
      const response = await fetch(`${SETS}index.json`);
      if (!response.ok) throw new Error("No set symbols are available.");
      return indexSchema.parse(await response.json());
    },
    staleTime: Infinity,
    gcTime: Infinity,
  });
  const code = setCode?.toLowerCase();
  const name = setName.toLowerCase();
  const entry = index.data?.find(
    (set) =>
      set.code === code ||
      set.name.toLowerCase() === name ||
      // Scryfall's full names carry subtitles: "Duskmourn: House of Horror".
      set.name.toLowerCase().startsWith(`${name}:`),
  );
  const remoteUrl =
    !index.isPending && !entry && code && /^[a-z0-9]{2,6}$/.test(code)
      ? `https://svgs.scryfall.io/sets/${code}.svg`
      : null;
  return {
    isSettled: !index.isPending,
    url: entry ? `${SETS}${entry.file}` : remoteUrl,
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
const ballotArtCache = new Map<string, Promise<string | null>>();
let scryfallQueue: Promise<unknown> = Promise.resolve();
let lastScryfallFetchAt = 0;
const SCRYFALL_MIN_INTERVAL_MS = 110;

function extractCardUris(
  card: z.infer<typeof scryfallCardSchema>,
): { artCrop: string | null; normal: string | null } {
  const face = card.image_uris ?? card.card_faces?.[0]?.image_uris;
  return {
    artCrop: face?.art_crop ?? null,
    normal: face?.normal ?? null,
  };
}

function enqueueScryfallFetch<T>(task: () => Promise<T>): Promise<T> {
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

function fetchSetShowcaseArt(code: string): Promise<SetShowcaseArt> {
  const existing = showcaseCache.get(code);
  if (existing) return existing;

  const promise = enqueueScryfallFetch(async (): Promise<SetShowcaseArt> => {
    try {
      const url = `https://api.scryfall.com/cards/search?q=${encodeURIComponent(
        `e:${code}`,
      )}&order=edhrec&unique=cards`;
      const response = await fetch(url);
      if (!response.ok) return EMPTY_SHOWCASE;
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
    } catch {
      return EMPTY_SHOWCASE;
    }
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
  const validCode = /^[a-z0-9]{2,6}$/.test(code) && code !== "mtg";
  const query = useQuery({
    queryKey: ["set-showcase-art-v1", code],
    queryFn: () => fetchSetShowcaseArt(code),
    enabled: enabled && validCode,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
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
