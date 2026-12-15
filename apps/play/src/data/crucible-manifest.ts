import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import bundledSourceManifest from "../../../../formats/crucible/manifest.json";
import { useAccount } from "../auth/AccountProvider";

const crucibleSetRefSchema = z.object({
  code: z.string(),
  name: z.string(),
  releasedAt: z.string(),
});

const crucibleBlockSchema = z.object({
  slot: z.string(),
  name: z.string(),
  era: z.string(),
  rotatesOutLabel: z.string(),
  rotatesOutAt: z.string().optional(),
  sets: z.array(crucibleSetRefSchema),
});

const crucibleBanEntrySchema = z.object({
  cardName: z.string(),
  printingId: z.string().optional(),
  reason: z.string(),
});

const crucibleBanlistSchema = z.object({
  revision: z.string(),
  effectiveAt: z.string(),
  entries: z.array(crucibleBanEntrySchema),
});

const crucibleWatchlistEntrySchema = z.object({
  cardName: z.string(),
  printingId: z.string().optional(),
  priority: z.string(),
  reason: z.string(),
});

const crucibleWatchlistSchema = z.object({
  revision: z.string().default(""),
  effectiveAt: z.string().default(""),
  entries: z.array(crucibleWatchlistEntrySchema).default([]),
});

const crucibleSeasonIdentitySchema = z.object({
  seasonId: z.string(),
  seasonLabel: z.string(),
  effectiveAt: z.string(),
});

const crucibleSeasonEntrySchema = crucibleSeasonIdentitySchema.extend({
  continuation: crucibleSeasonIdentitySchema.optional(),
  endsAt: z.string(),
  status: z.string(),
  blocks: z.array(crucibleBlockSchema),
  banlist: crucibleBanlistSchema,
  watchlist: crucibleWatchlistSchema.default({
    revision: "",
    effectiveAt: "",
    entries: [],
  }),
  notes: z.string(),
});

const crucibleSourceManifestSchema = z.object({
  schema: z.string(),
  formatKey: z.string(),
  name: z.string(),
  tagline: z.string(),
  deckRules: z.object({
    minMain: z.number().int().positive(),
    maxSideboard: z.number().int().nonnegative(),
    maxCopies: z.number().int().positive(),
    startingLife: z.number().int().positive(),
    matchStructure: z.string(),
  }),
  rotationPolicy: z.object({
    cadence: z.string(),
    quarterAlignment: z.string(),
    blockLifespanSeasons: z.number().int().positive(),
    coreSetLifespanSeasons: z.number().int().positive(),
    summary: z.string(),
  }),
  seasons: z.array(crucibleSeasonEntrySchema).min(1),
  weeklyEvents: z.array(
    z.object({
      slotKey: z.string(),
      title: z.string().optional(),
      formatKey: z.string().optional(),
      day: z.string(),
      timeEt: z.string(),
      regionalLabel: z.string(),
    }),
  ),
  announcements: z.array(
    z.object({
      id: z.string(),
      publishedAt: z.string(),
      printingId: z.string().optional(),
      title: z.string(),
      summary: z.string(),
    }),
  ),
});

const crucibleQueuedRotationSchema = z.object({
  seasonId: z.string(),
  seasonLabel: z.string(),
  effectiveAt: z.string(),
  endsAt: z.string(),
  status: z.string(),
  rotatingOutBlocks: z.array(crucibleBlockSchema),
  rotatingOutSetCodes: z.array(z.string()),
  stayingBlocks: z.array(crucibleBlockSchema),
  stayingSetCodes: z.array(z.string()),
  incomingBlocks: z.array(crucibleBlockSchema),
  incomingSetCodes: z.array(z.string()),
  preliminaryBanlist: z.object({
    revision: z.string(),
    effectiveAt: z.string(),
    entries: z.array(crucibleBanEntrySchema),
    addedBans: z.array(crucibleBanEntrySchema),
    removedBans: z.array(crucibleBanEntrySchema),
  }),
  preliminaryWatchlist: z
    .object({
      revision: z.string(),
      effectiveAt: z.string(),
      entries: z.array(crucibleWatchlistEntrySchema),
      addedWatchlist: z.array(crucibleWatchlistEntrySchema),
      removedWatchlist: z.array(crucibleWatchlistEntrySchema),
    })
    .default({
      revision: "",
      effectiveAt: "",
      entries: [],
      addedWatchlist: [],
      removedWatchlist: [],
    }),
  notes: z.string(),
});

const cruciblePublicManifestSchema = z.object({
  schema: z.string(),
  formatKey: z.string(),
  name: z.string(),
  tagline: z.string(),
  deckRules: crucibleSourceManifestSchema.shape.deckRules,
  rotation: z.object({
    cadence: z.string(),
    quarterAlignment: z.string(),
    blockLifespanSeasons: z.number().int().positive(),
    coreSetLifespanSeasons: z.number().int().positive(),
    seasonId: z.string(),
    seasonLabel: z.string(),
    effectiveAt: z.string(),
    nextRotationAt: z.string(),
    summary: z.string(),
  }),
  activeBlocks: z.array(crucibleBlockSchema),
  activeSetCodes: z.array(z.string()),
  banlist: crucibleBanlistSchema,
  watchlist: crucibleWatchlistSchema.default({
    revision: "",
    effectiveAt: "",
    entries: [],
  }),
  rotationQueue: z.array(crucibleQueuedRotationSchema),
  // The bundled format and older servers have no live calendar. A successful
  // query with no scheduled occurrences returns an empty array instead.
  upcomingEvents: z
    .array(
      z.object({
        startsAt: z.iso.datetime({ offset: true }),
        state: z.enum(["scheduled", "open"]),
        title: z.string().optional(),
        formatKey: z.string().optional(),
        setCode: z.string().optional(),
        packMix: z.array(z.string()).optional(),
      }),
    )
    .nullish(),
  weeklyEvents: crucibleSourceManifestSchema.shape.weeklyEvents,
  announcements: crucibleSourceManifestSchema.shape.announcements,
});

const crucibleManifestResponseSchema = z.object({
  status: z.literal("success"),
  data: cruciblePublicManifestSchema,
});

export type CrucibleManifest = z.infer<typeof cruciblePublicManifestSchema>;
type CrucibleSourceManifest = z.infer<typeof crucibleSourceManifestSchema>;
type CrucibleBlock = z.infer<typeof crucibleBlockSchema>;

function normalizeCardName(name: string): string {
  return name.trim().replaceAll("’", "'").toLowerCase();
}

function blockSetCodes(blocks: readonly CrucibleBlock[]): string[] {
  return blocks.flatMap((b) => b.sets.map((s) => s.code.toUpperCase()));
}

function blockId(block: CrucibleBlock): string {
  return `${block.name.toLowerCase()}:${block.sets.map((s) => s.code.toUpperCase()).join(",")}`;
}

/** Resolve the bundled source manifest into the exact same shape served by `GET /v1/formats/crucible`. */
function resolveSourceManifest(
  src: CrucibleSourceManifest,
  nowMs: number,
): CrucibleManifest {
  let activeIdx = 0;
  for (let i = 0; i < src.seasons.length; i++) {
    const season = src.seasons[i]!;
    if (season.status === "to_be_announced") continue;
    const eff = Date.parse(season.effectiveAt);
    if (Number.isFinite(eff) && eff <= nowMs) {
      activeIdx = i;
    }
  }
  const active = src.seasons[activeIdx]!;
  // A new season can share the same sets and rulings until the next rotation.
  const season =
    active.continuation && Date.parse(active.continuation.effectiveAt) <= nowMs
      ? active.continuation
      : active;
  const activeBanlist = {
    revision: active.banlist.revision,
    effectiveAt: active.banlist.effectiveAt,
    entries: [...active.banlist.entries],
  };
  const activeBanNames = new Set(
    activeBanlist.entries.map((e) => normalizeCardName(e.cardName)),
  );
  const activeWatchlist = {
    revision: active.watchlist.revision,
    effectiveAt: active.watchlist.effectiveAt,
    entries: active.watchlist.entries.filter(
      (e) => !activeBanNames.has(normalizeCardName(e.cardName)),
    ),
  };

  const rotationQueue: CrucibleManifest["rotationQueue"] = [];
  let prevBlocks = active.blocks;
  let prevBanEntries = activeBanlist.entries;
  let prevWatchEntries = activeWatchlist.entries;

  for (const next of src.seasons.slice(activeIdx + 1)) {
    const prevIds = new Set(prevBlocks.map(blockId));
    const nextIds = new Set(next.blocks.map(blockId));
    const rotatingOutBlocks = prevBlocks.filter(
      (b) => !nextIds.has(blockId(b)),
    );
    const stayingBlocks = next.blocks.filter((b) => prevIds.has(blockId(b)));
    const incomingBlocks = next.blocks.filter((b) => !prevIds.has(blockId(b)));

    const prevBans = new Set(
      prevBanEntries.map((e) => normalizeCardName(e.cardName)),
    );
    const nextBans = new Set(
      next.banlist.entries.map((e) => normalizeCardName(e.cardName)),
    );
    const addedBans = next.banlist.entries.filter(
      (e) => !prevBans.has(normalizeCardName(e.cardName)),
    );
    const removedBans = prevBanEntries.filter(
      (e) => !nextBans.has(normalizeCardName(e.cardName)),
    );

    const nextWatchEntries = next.watchlist.entries.filter(
      (e) => !nextBans.has(normalizeCardName(e.cardName)),
    );
    const prevWatchNames = new Set(
      prevWatchEntries.map((e) => normalizeCardName(e.cardName)),
    );
    const nextWatchNames = new Set(
      nextWatchEntries.map((e) => normalizeCardName(e.cardName)),
    );
    const addedWatchlist = nextWatchEntries.filter(
      (e) => !prevWatchNames.has(normalizeCardName(e.cardName)),
    );
    const removedWatchlist = prevWatchEntries.filter(
      (e) => !nextWatchNames.has(normalizeCardName(e.cardName)),
    );

    rotationQueue.push({
      seasonId: next.seasonId,
      seasonLabel: next.seasonLabel,
      effectiveAt: next.effectiveAt,
      endsAt: next.endsAt,
      status: next.status,
      rotatingOutBlocks,
      rotatingOutSetCodes: blockSetCodes(rotatingOutBlocks),
      stayingBlocks,
      stayingSetCodes: blockSetCodes(stayingBlocks),
      incomingBlocks,
      incomingSetCodes: blockSetCodes(incomingBlocks),
      preliminaryBanlist: {
        revision: next.banlist.revision,
        effectiveAt: next.banlist.effectiveAt,
        entries: next.banlist.entries,
        addedBans,
        removedBans,
      },
      preliminaryWatchlist: {
        revision: next.watchlist.revision,
        effectiveAt: next.watchlist.effectiveAt,
        entries: nextWatchEntries,
        addedWatchlist,
        removedWatchlist,
      },
      notes: next.notes,
    });
    prevBlocks = next.blocks;
    prevBanEntries = next.banlist.entries;
    prevWatchEntries = nextWatchEntries;
  }

  return {
    schema: src.schema,
    formatKey: src.formatKey,
    name: src.name,
    tagline: src.tagline,
    deckRules: src.deckRules,
    rotation: {
      cadence: src.rotationPolicy.cadence,
      quarterAlignment: src.rotationPolicy.quarterAlignment,
      blockLifespanSeasons: src.rotationPolicy.blockLifespanSeasons,
      coreSetLifespanSeasons: src.rotationPolicy.coreSetLifespanSeasons,
      seasonId: season.seasonId,
      seasonLabel: season.seasonLabel,
      effectiveAt: season.effectiveAt,
      nextRotationAt: rotationQueue[0]?.effectiveAt ?? active.endsAt,
      summary: src.rotationPolicy.summary,
    },
    activeBlocks: active.blocks,
    activeSetCodes: blockSetCodes(active.blocks),
    banlist: activeBanlist,
    watchlist: activeWatchlist,
    rotationQueue,
    weeklyEvents: src.weeklyEvents,
    announcements: src.announcements,
  };
}

const PARSED_SOURCE_MANIFEST = crucibleSourceManifestSchema.parse(
  bundledSourceManifest,
);

// Older v2 servers omit illustration IDs. Match only the artwork by identity,
// keeping the server's card lists, announcements and dates authoritative.
const cardArt = new Map(
  PARSED_SOURCE_MANIFEST.seasons.flatMap((season) =>
    [...season.banlist.entries, ...season.watchlist.entries].map(
      (entry) => [entry.cardName, entry.printingId] as const,
    ),
  ),
);
const announcementArt = new Map(
  PARSED_SOURCE_MANIFEST.announcements.map((entry) => [
    entry.id,
    entry.printingId,
  ]),
);

function addMissingArt(manifest: CrucibleManifest) {
  // The schema parser creates a separate object, leaving the raw API response intact.
  for (const entry of [
    ...manifest.banlist.entries,
    ...manifest.watchlist.entries,
  ]) {
    entry.printingId ??= cardArt.get(entry.cardName);
  }
  for (const entry of manifest.announcements) {
    entry.printingId ??= announcementArt.get(entry.id);
  }
  return manifest;
}

/**
 * Fetches the live public Crucible format manifest (`GET /v1/formats/crucible`,
 * rate-limited to 1 req/min per IP) with the repo-bundled manifest as immediate
 * initial/fallback data so `/crucible` always renders cleanly.
 */
export function useCrucibleManifest({ watchingEvents = false } = {}) {
  const { services } = useAccount();
  const origin = services?.api.origin?.replace(/\/$/, "") ?? "";
  const apiEndpoint = origin
    ? `${origin}/v1/formats/crucible`
    : "/v1/formats/crucible";

  const query = useQuery({
    queryKey: ["public-crucible-manifest", origin],
    enabled: Boolean(origin),
    staleTime: 60_000,
    refetchOnWindowFocus: watchingEvents,
    refetchInterval: ({ state }) =>
      watchingEvents ||
      (state.error instanceof ManifestHttpError && state.error.status === 429)
        ? 60_000
        : 5 * 60_000,
    gcTime: 5 * 60_000,
    retry: false,
    // Let the shared GET finish across remounts. An aborted request can
    // still consume the one allowed request per minute.
    queryFn: async () => {
      const response = await fetch(apiEndpoint, {
        method: "GET",
        headers: { Accept: "application/json" },
      });
      if (!response.ok) {
        throw new ManifestHttpError(response.status);
      }
      const body: unknown = await response.json();
      const parsed = crucibleManifestResponseSchema.parse(body);
      return {
        manifest: addMissingArt(parsed.data),
        body,
        status: response.status,
      };
    },
  });

  const rateLimited =
    query.error instanceof ManifestHttpError && query.error.status === 429;
  const showFallback = !query.isFetching && !query.isSuccess && !rateLimited;

  return {
    // Resolve again after failed refreshes so scheduled changes still take
    // effect when a tab stays open across midnight and the API is offline.
    manifest:
      query.data?.manifest ??
      resolveSourceManifest(PARSED_SOURCE_MANIFEST, Date.now()),
    apiEndpoint,
    body: query.data?.body,
    // A rate limit only affects retry timing. Keep the displayed response's
    // status, or leave it blank when we only have the bundled manifest.
    status: showFallback
      ? query.error instanceof ManifestHttpError
        ? query.error.status
        : null
      : query.data?.status,
    showFallback,
    pending: query.isFetching,
    refresh: () => query.refetch({ cancelRefetch: false }),
    retryAt: (rateLimited ? query.errorUpdatedAt : query.dataUpdatedAt) + 60_000,
  };
}

class ManifestHttpError extends Error {
  constructor(readonly status: number) {
    super(`Crucible manifest returned HTTP ${status}`);
  }
}
