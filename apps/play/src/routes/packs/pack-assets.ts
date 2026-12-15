import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { localPrintFonts, packStill } from "@spellwake/booster-pack";
import { useScryfallSetsQuery } from "../../data/scryfall-sets";
import { scryfallImage } from "../../data/scryfall-images";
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
      "pack-still-v4-press",
      localPrintFonts ? "study" : "release",
      setName,
      product,
      symbol.code ?? setCode ?? null,
      artUrl ?? null,
      symbol.url,
      STILL_WIDTH,
    ],
    queryFn: () =>
      packStill(
        packPrint(setName, product, symbol.url, artUrl, symbol.code ?? setCode),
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

const showcaseCache = new Map<string, SetShowcaseArt>();
const ballotArtCache = new Map<string, Promise<string | null>>();

type ScryfallQueueEntry = {
  readonly run: () => Promise<void>;
  readonly cancel: () => void;
};

const scryfallWaiters: ScryfallQueueEntry[] = [];
let scryfallActive = false;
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

function pumpScryfallQueue(): void {
  if (scryfallActive) return;
  const next = scryfallWaiters.shift();
  if (!next) return;
  scryfallActive = true;
  void next.run().finally(() => {
    scryfallActive = false;
    pumpScryfallQueue();
  });
}

export function enqueueScryfallFetch<T>(
  task: () => Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  const abortErr = () =>
    typeof DOMException !== "undefined"
      ? new DOMException("Scryfall fetch aborted.", "AbortError")
      : new Error("Scryfall fetch aborted.");
  if (signal?.aborted) {
    return Promise.reject(abortErr());
  }
  return new Promise<T>((resolve, reject) => {
    let settled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const cleanup = () => {
      if (timer !== null) {
        clearTimeout(timer);
        timer = null;
      }
      signal?.removeEventListener("abort", onAbort);
    };
    const onAbort = () => {
      if (settled) return;
      settled = true;
      cleanup();
      const idx = scryfallWaiters.indexOf(entry);
      if (idx !== -1) scryfallWaiters.splice(idx, 1);
      reject(abortErr());
    };
    const entry: ScryfallQueueEntry = {
      cancel: onAbort,
      run: async () => {
        if (settled || signal?.aborted) {
          onAbort();
          return;
        }
        const wait =
          SCRYFALL_MIN_INTERVAL_MS - (Date.now() - lastScryfallFetchAt);
        if (wait > 0) {
          const waited = await new Promise<boolean>((done) => {
            if (settled || signal?.aborted) {
              done(false);
              return;
            }
            const onWaitAbort = () => {
              if (timer !== null) {
                clearTimeout(timer);
                timer = null;
              }
              done(false);
            };
            signal?.addEventListener("abort", onWaitAbort, { once: true });
            timer = setTimeout(() => {
              timer = null;
              signal?.removeEventListener("abort", onWaitAbort);
              done(true);
            }, wait);
          });
          if (!waited || settled || signal?.aborted) {
            onAbort();
            return;
          }
        }
        if (settled || signal?.aborted) {
          onAbort();
          return;
        }
        lastScryfallFetchAt = Date.now();
        try {
          const result = await task();
          if (settled) return;
          settled = true;
          cleanup();
          resolve(result);
        } catch (err) {
          if (settled) return;
          settled = true;
          cleanup();
          reject(err);
        }
      },
    };
    signal?.addEventListener("abort", onAbort, { once: true });
    scryfallWaiters.push(entry);
    pumpScryfallQueue();
  });
}

export type FormatShowcasePrinting = {
  readonly name: string;
  readonly set: string;
  readonly collectorNumber: string;
  readonly releasedAt: string;
  readonly frame: "1993" | "2003" | "2015";
  readonly scryfallId: string;
};

/**
 * Hardcoded, era-accurate Scryfall printings for all 16 supported formats.
 * Pinned to exact printing UUIDs so border, frame, and release date match each
 * format's era (FDN for Standard/Future Standard, Storm Crow for Penny Dreadful).
 */
export const FORMAT_SHOWCASE_PRINTINGS: Readonly<
  Record<string, FormatShowcasePrinting>
> = {
  standard: {
    name: "Day of Judgment",
    set: "FDN",
    collectorNumber: "140",
    releasedAt: "2024-11-15",
    frame: "2015",
    scryfallId: "96e84bdc-8a9a-4c58-ba8b-9f052fd60069",
  },
  future: {
    name: "Omniscience",
    set: "FDN",
    collectorNumber: "161",
    releasedAt: "2024-11-15",
    frame: "2015",
    scryfallId: "d33d91d0-1506-45e4-9def-975bf901815e",
  },
  pioneer: {
    name: "Thoughtseize",
    set: "THS",
    collectorNumber: "107",
    releasedAt: "2013-09-27",
    frame: "2003",
    scryfallId: "65b7275a-5305-42e6-b5c3-8b88568b4e28",
  },
  modern: {
    name: "Snapcaster Mage",
    set: "ISD",
    collectorNumber: "78",
    releasedAt: "2011-09-30",
    frame: "2003",
    scryfallId: "9e5b279e-4670-4a1e-87d0-3cab7e4f9e58",
  },
  legacy: {
    name: "Force of Will",
    set: "ALL",
    collectorNumber: "28",
    releasedAt: "1996-06-10",
    frame: "1993",
    scryfallId: "9a879b60-4381-447d-8a5a-8e0b6a1d49ca",
  },
  vintage: {
    name: "Black Lotus",
    set: "LEA",
    collectorNumber: "232",
    releasedAt: "1993-08-05",
    frame: "1993",
    scryfallId: "b0faa7f2-b547-42c4-a810-839da50dadfe",
  },
  commander: {
    name: "Sol Ring",
    set: "CMD",
    collectorNumber: "261",
    releasedAt: "2011-06-17",
    frame: "2003",
    scryfallId: "71357a3d-9a9f-4ec6-8e01-1966b220206c",
  },
  pauper: {
    name: "Counterspell",
    set: "ICE",
    collectorNumber: "64",
    releasedAt: "1995-06-03",
    frame: "1993",
    scryfallId: "aedbcbaa-40f0-485f-8427-778edc2d2ec0",
  },
  premodern: {
    name: "Swords to Plowshares",
    set: "ICE",
    collectorNumber: "54",
    releasedAt: "1995-06-03",
    frame: "1993",
    scryfallId: "375fd2cb-443b-4be4-ad60-6d1a8e74f510",
  },
  oldschool: {
    name: "Shivan Dragon",
    set: "LEA",
    collectorNumber: "174",
    releasedAt: "1993-08-05",
    frame: "1993",
    scryfallId: "fefbf149-f988-4f8b-9f53-56f5878116a6",
  },
  predh: {
    name: "Elesh Norn, Grand Cenobite",
    set: "NPH",
    collectorNumber: "9",
    releasedAt: "2011-05-13",
    frame: "2003",
    scryfallId: "b66390d6-1649-4bfa-92d3-77664650d552",
  },
  oathbreaker: {
    name: "Liliana of the Veil",
    set: "ISD",
    collectorNumber: "105",
    releasedAt: "2011-09-30",
    frame: "2003",
    scryfallId: "ac506c17-adc8-49c6-9d8d-43db7cb1ec9d",
  },
  paupercommander: {
    name: "Gray Merchant of Asphodel",
    set: "THS",
    collectorNumber: "89",
    releasedAt: "2013-09-27",
    frame: "2003",
    scryfallId: "b06078ce-f534-4e16-9a70-d51620a33eb2",
  },
  duel: {
    name: "Aragorn, King of Gondor",
    set: "LTC",
    collectorNumber: "5",
    releasedAt: "2023-06-23",
    frame: "2015",
    scryfallId: "1c7ac04c-8510-468b-aa6f-f249bde9ff87",
  },
  penny: {
    name: "Storm Crow",
    set: "ALL",
    collectorNumber: "36a",
    releasedAt: "1996-06-10",
    frame: "1993",
    scryfallId: "a2d4ea78-16f1-46ac-8a60-db20c37aad5e",
  },
  tlr: {
    name: "Geist of Saint Traft",
    set: "ISD",
    collectorNumber: "213",
    releasedAt: "2011-09-30",
    frame: "2003",
    scryfallId: "35b57113-b39a-460b-b4aa-02606b40bbd0",
  },
  crucible: {
    name: "Nykthos, Shrine to Nyx",
    set: "THS",
    collectorNumber: "223",
    releasedAt: "2013-09-27",
    frame: "2003",
    scryfallId: "834b27a0-dfd7-4f96-8cde-cacac4b24acc",
  },
};

const FORMAT_SHOWCASE_ALIASES: Readonly<Record<string, string>> = {
  "pre-fire-modern": "modern",
  "canadian-highlander": "vintage",
  "future-standard": "future",
  "tiny-leaders-reborn": "tlr",
};

/**
 * Synchronously resolves the hardcoded era-accurate showcase card (normal face +
 * art_crop backdrop) for a Constructed format from its pinned Scryfall printing ID.
 */
export function resolveFormatShowcaseCard(
  scryfallFormat: string | null | undefined,
): FormatShowcaseCard {
  const normalized = scryfallFormat?.trim().toLowerCase() ?? "";
  if (!normalized) return EMPTY_FORMAT_CARD;
  const canonicalKey = FORMAT_SHOWCASE_ALIASES[normalized] ?? normalized;
  const printing = FORMAT_SHOWCASE_PRINTINGS[canonicalKey];
  if (!printing) return EMPTY_FORMAT_CARD;
  return {
    isSettled: true,
    artUrl: scryfallImage(printing.scryfallId, "art_crop"),
    faceUrl: scryfallImage(printing.scryfallId, "normal"),
    name: printing.name,
  };
}

/**
 * Returns the hardcoded era-accurate showcase card for a Constructed format.
 * Synchronous — no Scryfall API query or runtime fallback.
 */
export function useFormatShowcaseCard(
  scryfallFormat: string | null | undefined,
  enabled = true,
): FormatShowcaseCard {
  if (!enabled) return { ...EMPTY_FORMAT_CARD, isSettled: false };
  return resolveFormatShowcaseCard(scryfallFormat);
}

function fetchSetShowcaseArt(
  code: string,
  signal?: AbortSignal,
): Promise<SetShowcaseArt> {
  const cached = showcaseCache.get(code);
  if (cached) return Promise.resolve(cached);

  return enqueueScryfallFetch(async (): Promise<SetShowcaseArt> => {
    const url = `https://api.scryfall.com/cards/search?q=${encodeURIComponent(
      `e:${code}`,
    )}&order=edhrec&unique=cards`;
    const response = await fetch(url, {
      headers: { Accept: "application/json" },
      ...(signal ? { signal } : {}),
    });
    if (response.status === 404) {
      showcaseCache.set(code, EMPTY_SHOWCASE);
      return EMPTY_SHOWCASE;
    }
    if (!response.ok) {
      throw new Error(`Scryfall set search failed (${response.status})`);
    }
    const parsed = scryfallSearchSchema.safeParse(await response.json());
    if (!parsed.success || !parsed.data.data?.length) {
      showcaseCache.set(code, EMPTY_SHOWCASE);
      return EMPTY_SHOWCASE;
    }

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

    const result: SetShowcaseArt = {
      isSettled: true,
      artUrl: artCrops[0] ?? null,
      secondaryArtUrl: artCrops[1] ?? artCrops[0] ?? null,
      commanderCardUrl: commanderCardUrl ?? normals[0] ?? null,
      dropCardUrls: normals,
    };
    showcaseCache.set(code, result);
    return result;
  }, signal);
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
    queryFn: ({ signal }) => fetchSetShowcaseArt(code, signal),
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
