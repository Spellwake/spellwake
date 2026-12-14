import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import {
  ballotPageSchema,
  identifierSchema,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useDeckLibrary } from "../../data/account";
import { useEconomicInventory } from "../../data/economy-queries";
import { isUpcomingBallotSeason } from "../../market/supply-sources";
import type { UpdatesSource } from "../../messaging/updates-source";
import { destinationFor, type Destination } from "../../routes/navigation";

type DestinationId = Destination["id"];

const STORAGE_PREFIX = "spellwake.shell-notifications.v1:";
const NOTIFY_EVENT = "spellwake:shell-notify";

const destinationIdSchema = z.enum([
  "open-play",
  "collection",
  "market",
  "league",
]);

const storeSchema = z.object({
  unseenSections: z.record(z.string(), z.boolean()).default({}),
  unseenDestinations: z
    .partialRecord(destinationIdSchema, z.boolean())
    .default({}),
  baselines: z
    .object({
      collectionPackCounts: z.record(z.string(), z.string()).optional(),
      collectionCardSummary: z
        .object({ total: z.string(), unique: z.number() })
        .optional(),
      collectionDeckIds: z.array(z.string()).optional(),
      openPlayDeckIds: z.array(z.string()).optional(),
      supplyDropCodes: z.array(z.string()).optional(),
      supplyBallotCutoff: z.string().nullable().optional(),
      seenListingUpdateIds: z.array(z.string()).optional(),
      seenTableInviteIds: z.array(z.string()).optional(),
      leagueRankSignature: z.string().optional(),
    })
    .default({}),
});

type ShellNotificationStore = z.infer<typeof storeSchema>;

const EMPTY_STORE: ShellNotificationStore = {
  unseenSections: {},
  unseenDestinations: {},
  baselines: {},
};
const EMPTY_ACCOUNT_COMMAND_NOTIFICATIONS: Partial<Record<string, boolean>> =
  {};

const seasonItemSchema = z.object({
  id: identifierSchema,
  state: z.string(),
  startAt: z.string(),
});

const rankItemSchema = z.object({
  formatId: identifierSchema,
  seasonId: identifierSchema,
  rating: z.string(),
  tier: z.string().nullable().optional(),
});

function readStore(accountId: string | null): ShellNotificationStore {
  if (!accountId) return EMPTY_STORE;
  try {
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${accountId}`);
    if (!raw) return EMPTY_STORE;
    const parsed = storeSchema.safeParse(JSON.parse(raw));
    return parsed.success ? parsed.data : EMPTY_STORE;
  } catch {
    return EMPTY_STORE;
  }
}

function writeStore(accountId: string, store: ShellNotificationStore): void {
  try {
    window.localStorage.setItem(
      `${STORAGE_PREFIX}${accountId}`,
      JSON.stringify(store),
    );
  } catch {
    // Storage quota or private browsing; keep in-memory state working.
  }
}

function hasAddedQuantity(
  previous: Record<string, string>,
  next: Record<string, string>,
): boolean {
  for (const [assetId, owned] of Object.entries(next)) {
    const prevOwned = previous[assetId];
    if (prevOwned === undefined) return true;
    try {
      if (BigInt(owned) > BigInt(prevOwned)) return true;
    } catch {
      if (owned !== prevOwned) return true;
    }
  }
  return false;
}

function hasAddedId(
  previous: readonly string[],
  next: readonly string[],
): boolean {
  const seen = new Set(previous);
  return next.some((id) => !seen.has(id));
}

function sameRecord(
  a: Record<string, string> | undefined,
  b: Record<string, string>,
): boolean {
  if (!a) return false;
  const aKeys = Object.keys(a);
  const bKeys = Object.keys(b);
  if (aKeys.length !== bKeys.length) return false;
  return aKeys.every((key) => a[key] === b[key]);
}

function sameList(
  a: readonly string[] | undefined,
  b: readonly string[],
): boolean {
  if (!a || a.length !== b.length) return false;
  return a.every((value, index) => value === b[index]);
}

function markSectionIfUnseen(
  store: ShellNotificationStore,
  sectionPath: string,
  currentPathname: string,
): ShellNotificationStore {
  if (currentPathname === sectionPath) return store;
  const dest = destinationFor(sectionPath);
  const currentDest = destinationFor(currentPathname);
  const nextSections = store.unseenSections[sectionPath]
    ? store.unseenSections
    : { ...store.unseenSections, [sectionPath]: true };
  const shouldMarkDest = dest !== undefined && currentDest?.id !== dest.id;
  const nextDestinations =
    shouldMarkDest && !store.unseenDestinations[dest.id]
      ? { ...store.unseenDestinations, [dest.id]: true }
      : store.unseenDestinations;
  if (
    nextSections === store.unseenSections &&
    nextDestinations === store.unseenDestinations
  ) {
    return store;
  }
  return {
    ...store,
    unseenSections: nextSections,
    unseenDestinations: nextDestinations,
  };
}

/**
 * Triggers a shell notification dot for a section (and its parent destination
 * when the user is currently in another destination). Useful for features like
 * Cubes or Tables when new items or invites arrive asynchronously.
 */
export function notifyShellSection(sectionPath: string): void {
  window.dispatchEvent(
    new CustomEvent<{ sectionPath: string }>(NOTIFY_EVENT, {
      detail: { sectionPath },
    }),
  );
}

export type ShellNotifications = {
  destinationNotifications: Partial<Record<DestinationId, boolean>>;
  sectionNotifications: Partial<Record<string, boolean>>;
  hasAccountNotification: boolean;
  accountCommandNotifications: Partial<Record<string, boolean>>;
};

/**
 * Real-time shell notification dot tracker.
 *
 * - Establishes per-account baselines silently on first load (never fires false dots).
 * - Only lights up a section dot (and its top-level destination dot) when new activity
 *   occurs while the user is not already on that section.
 * - Clicking a top-level destination clears that destination's dot immediately;
 *   each sidebar section's dot clears when the user visits that section.
 */
export function useShellNotifications(
  pathname: string,
  updates: UpdatesSource,
  enabled: boolean,
): ShellNotifications {
  const { state, services } = useAccount();
  const owner =
    enabled && state.status === "ready" && state.session.accountId
      ? state.session
      : null;
  const accountId = owner?.accountId ?? null;

  const [store, setStore] = useState<ShellNotificationStore>(() =>
    readStore(accountId),
  );
  const lastPersistedStoreRef = useRef<ShellNotificationStore>(store);
  const pendingWriteRef = useRef<{
    accountId: string;
    store: ShellNotificationStore;
  } | null>(null);
  const writeTimerRef = useRef<number | null>(null);
  const cardCountsRef = useRef<Record<string, string> | null>(null);

  const flushWrite = useCallback(() => {
    if (writeTimerRef.current !== null) {
      window.clearTimeout(writeTimerRef.current);
      writeTimerRef.current = null;
    }
    const pending = pendingWriteRef.current;
    if (pending) {
      pendingWriteRef.current = null;
      writeStore(pending.accountId, pending.store);
    }
  }, []);

  useEffect(() => {
    flushWrite();
    cardCountsRef.current = null;
    const hydrated = readStore(accountId);
    lastPersistedStoreRef.current = hydrated;
    setStore(hydrated);
  }, [accountId, flushWrite]);

  // Debounce localStorage persistence in an effect rather than inside setStore
  // updaters so React state updaters remain pure under StrictMode.
  useEffect(() => {
    if (!accountId || store === lastPersistedStoreRef.current) return;
    lastPersistedStoreRef.current = store;
    pendingWriteRef.current = { accountId, store };
    if (writeTimerRef.current !== null) {
      window.clearTimeout(writeTimerRef.current);
    }
    writeTimerRef.current = window.setTimeout(() => {
      writeTimerRef.current = null;
      const pending = pendingWriteRef.current;
      if (pending) {
        pendingWriteRef.current = null;
        writeStore(pending.accountId, pending.store);
      }
    }, 500);
  }, [accountId, store]);

  useEffect(() => {
    window.addEventListener("pagehide", flushWrite);
    return () => {
      window.removeEventListener("pagehide", flushWrite);
      flushWrite();
    };
  }, [flushWrite]);

  const mutateStore = useCallback(
    (
      updater: (current: ShellNotificationStore) => ShellNotificationStore,
    ): void => {
      if (!accountId) return;
      setStore(updater);
    },
    [accountId],
  );

  const pathnameRef = useRef(pathname);
  pathnameRef.current = pathname;

  // Clear the visited destination dot immediately when entering that destination,
  // and clear the visited section dot when opening that section.
  useEffect(() => {
    if (!accountId) return;
    mutateStore((current) => {
      const dest = destinationFor(pathname);
      let nextDestinations = current.unseenDestinations;
      let nextSections = current.unseenSections;

      if (dest && current.unseenDestinations[dest.id]) {
        nextDestinations = { ...current.unseenDestinations };
        delete nextDestinations[dest.id];
      }

      const sectionsToClear = [pathname];
      if (pathname === "/open-play/lobby") {
        sectionsToClear.push("/open-play/tables");
      } else if (pathname === "/collection/lobby") {
        sectionsToClear.push("/collection/tables");
      }

      for (const path of sectionsToClear) {
        if (nextSections[path]) {
          if (nextSections === current.unseenSections) {
            nextSections = { ...current.unseenSections };
          }
          delete nextSections[path];
        }
      }

      if (
        nextDestinations === current.unseenDestinations &&
        nextSections === current.unseenSections
      ) {
        return current;
      }
      return {
        ...current,
        unseenDestinations: nextDestinations,
        unseenSections: nextSections,
      };
    });
  }, [accountId, pathname, mutateStore]);

  // Allow any feature module (e.g. Cubes, Tables) to report a new unseen event.
  useEffect(() => {
    if (!accountId) return;
    const onNotify = (event: Event) => {
      const detail = (event as CustomEvent<{ sectionPath?: string }>).detail;
      if (!detail?.sectionPath) return;
      mutateStore((current) =>
        markSectionIfUnseen(current, detail.sectionPath!, pathnameRef.current),
      );
    };
    window.addEventListener(NOTIFY_EVENT, onNotify);
    return () => window.removeEventListener(NOTIFY_EVENT, onNotify);
  }, [accountId, mutateStore]);

  // 1. Decks (Collection & Open Play)
  const deckLibrary = useDeckLibrary();
  useEffect(() => {
    if (!accountId || !deckLibrary.data) return;
    const items = deckLibrary.data.pages.flatMap((page) => page.items);
    const collectionDeckIds = items
      .filter((deck) => deck.mode === "collection")
      .map((deck) => deck.id)
      .sort();
    const openPlayDeckIds = items
      .filter((deck) => deck.mode === "open")
      .map((deck) => deck.id)
      .sort();

    mutateStore((current) => {
      const prevCol = current.baselines.collectionDeckIds;
      const prevOpen = current.baselines.openPlayDeckIds;
      if (
        sameList(prevCol, collectionDeckIds) &&
        sameList(prevOpen, openPlayDeckIds)
      ) {
        return current;
      }
      let next: ShellNotificationStore = {
        ...current,
        baselines: {
          ...current.baselines,
          collectionDeckIds,
          openPlayDeckIds,
        },
      };
      if (prevCol && hasAddedId(prevCol, collectionDeckIds)) {
        next = markSectionIfUnseen(next, "/collection/decks", pathnameRef.current);
      }
      if (prevOpen && hasAddedId(prevOpen, openPlayDeckIds)) {
        next = markSectionIfUnseen(next, "/open-play/decks", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, deckLibrary.data, mutateStore]);

  // 2. Inventory (Collection Packs & Cards)
  // Keep full per-card map in memory only and persist a compact total/unique summary
  // so large collections never stall localStorage JSON/Zod parsing on every load.
  const inventory = useEconomicInventory(Boolean(owner));
  useEffect(() => {
    if (!accountId || !inventory.data) return;
    const items = inventory.data.pages.flatMap((page) => page.items);
    const packCounts: Record<string, string> = {};
    const cardCounts: Record<string, string> = {};
    let totalCards = 0n;
    let uniqueCards = 0;
    for (const item of items) {
      if (item.asset.kind === "pack" || item.asset.kind === "sealed_product") {
        packCounts[item.assetId] = item.owned;
      } else if (item.asset.kind === "card") {
        cardCounts[item.assetId] = item.owned;
        uniqueCards += 1;
        try {
          totalCards += BigInt(item.owned);
        } catch {
          // Ignore malformed quantity strings.
        }
      }
    }
    const nextCardSummary = {
      total: totalCards.toString(),
      unique: uniqueCards,
    };
    const prevMemoryCards = cardCountsRef.current;
    const addedCardInSession =
      prevMemoryCards !== null && hasAddedQuantity(prevMemoryCards, cardCounts);
    cardCountsRef.current = cardCounts;

    mutateStore((current) => {
      const prevPacks = current.baselines.collectionPackCounts;
      const prevCardSummary = current.baselines.collectionCardSummary;
      const summaryUnchanged =
        prevCardSummary?.total === nextCardSummary.total &&
        prevCardSummary?.unique === nextCardSummary.unique;
      if (
        sameRecord(prevPacks, packCounts) &&
        summaryUnchanged &&
        !addedCardInSession
      ) {
        return current;
      }
      let next: ShellNotificationStore = {
        ...current,
        baselines: {
          ...current.baselines,
          collectionPackCounts: packCounts,
          collectionCardSummary: nextCardSummary,
        },
      };
      if (prevPacks && hasAddedQuantity(prevPacks, packCounts)) {
        next = markSectionIfUnseen(next, "/collection/packs", pathnameRef.current);
      }
      let addedAcrossSession = false;
      if (prevCardSummary) {
        try {
          addedAcrossSession =
            BigInt(nextCardSummary.total) > BigInt(prevCardSummary.total) ||
            nextCardSummary.unique > prevCardSummary.unique;
        } catch {
          addedAcrossSession = nextCardSummary.unique > prevCardSummary.unique;
        }
      }
      if (addedCardInSession || addedAcrossSession) {
        next = markSectionIfUnseen(next, "/collection/cards", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, inventory.data, mutateStore]);

  // 3. Market Supply (new supply drop or new voting window opened)
  const supplyShop = useQuery({
    queryKey: ["set-supply-shop", owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const result = await services.api.supplyShop(
        await ownerBearer(services, owner),
        undefined,
        signal,
      );
      if (result.status !== "success") return null;
      return result.data.pools;
    },
  });

  useEffect(() => {
    if (!accountId || !supplyShop.data) return;
    const dropCodes = Array.from(
      new Set(supplyShop.data.map((pool) => pool.setCode.toUpperCase())),
    ).sort();

    mutateStore((current) => {
      const prevCodes = current.baselines.supplyDropCodes;
      if (sameList(prevCodes, dropCodes)) return current;
      let next: ShellNotificationStore = {
        ...current,
        baselines: { ...current.baselines, supplyDropCodes: dropCodes },
      };
      if (prevCodes && hasAddedId(prevCodes, dropCodes)) {
        next = markSectionIfUnseen(next, "/market/supply", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, supplyShop.data, mutateStore]);

  // Shared seasons list for supply ballot + league rank queries (avoids double fetch).
  const shellSeasons = useQuery({
    queryKey: ["shell-seasons", owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      const items: z.infer<typeof seasonItemSchema>[] = [];
      let cursor: string | null = null;
      for (let pageIndex = 0; pageIndex < 20; pageIndex += 1) {
        const seasonsRes = await services.api.seasons(bearer, cursor, 100, signal);
        if (seasonsRes.status !== "success") return items.length ? items : null;
        const parsedSeasons = z
          .object({
            items: z.array(seasonItemSchema),
            nextCursor: z.string().nullable().optional(),
          })
          .safeParse(seasonsRes.data);
        if (!parsedSeasons.success) return items.length ? items : null;
        items.push(...parsedSeasons.data.items);
        if (!parsedSeasons.data.nextCursor) break;
        cursor = parsedSeasons.data.nextCursor;
      }
      return items;
    },
  });

  const supplyBallot = useQuery({
    queryKey: [
      "shell-supply-ballot",
      owner?.accountId,
      owner?.sessionId,
      shellSeasons.data?.map((s) => `${s.id}:${s.state}:${s.startAt}`).join(",") ?? "",
    ],
    enabled: Boolean(owner && services && shellSeasons.data),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !shellSeasons.data) return null;
      // Auto-created quarterly seasons use `state = 'planned'` (as well as legacy `'scheduled'`).
      // Match the exact upcoming-season filter used by connected-supply and trust `parsed.data.isOpen`.
      const ordered = shellSeasons.data
        .filter((season) => isUpcomingBallotSeason(season.startAt))
        .sort((a, b) => Date.parse(a.startAt) - Date.parse(b.startAt));
      if (!ordered.length) return null;
      const bearer = await ownerBearer(services, owner);
      for (const season of ordered) {
        const ballotRes = await services.api.seasonBallot(
          bearer,
          season.id,
          signal,
        );
        if (ballotRes.status === "error") {
          throw new Error("supply ballot read failed");
        }
        if (ballotRes.status !== "success") continue;
        const parsed = ballotPageSchema.safeParse(ballotRes.data);
        if (!parsed.success) continue;
        if (parsed.data.isOpen) return parsed.data.cutoff;
      }
      return null;
    },
  });

  useEffect(() => {
    if (!accountId || supplyBallot.data === undefined) return;
    const cutoff = supplyBallot.data;
    mutateStore((current) => {
      const prevCutoff = current.baselines.supplyBallotCutoff;
      if (prevCutoff === cutoff) return current;
      let next: ShellNotificationStore = {
        ...current,
        baselines: { ...current.baselines, supplyBallotCutoff: cutoff },
      };
      if (prevCutoff !== undefined && cutoff !== null && cutoff !== prevCutoff) {
        next = markSectionIfUnseen(next, "/market/supply", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, supplyBallot.data, mutateStore]);

  // 4. My listings activity & Table invites from live updates feed.
  // Union-merge seen IDs (capped at 500) and only fire dots for unread (`isNew`)
  // items so expanding Messages from 1 page to 5 pages never re-notifies old items.
  useEffect(() => {
    if (!accountId || updates.status !== "ready") return;
    const allListingIds = updates.items
      .filter((item) => item.kind === "sold")
      .map((item) => item.id);
    const newListingIds = updates.items
      .filter((item) => item.kind === "sold" && item.isNew)
      .map((item) => item.id);
    const allInviteIds = updates.items
      .filter((item) => item.kind === "game-invite")
      .map((item) => item.id);
    const newInviteIds = updates.items
      .filter((item) => item.kind === "game-invite" && item.isNew)
      .map((item) => item.id);

    mutateStore((current) => {
      const prevListings = current.baselines.seenListingUpdateIds;
      const prevInvites = current.baselines.seenTableInviteIds;
      const mergedListings = Array.from(
        new Set([...(prevListings ?? []), ...allListingIds]),
      ).slice(-500);
      const mergedInvites = Array.from(
        new Set([...(prevInvites ?? []), ...allInviteIds]),
      ).slice(-500);
      if (
        sameList(prevListings, mergedListings) &&
        sameList(prevInvites, mergedInvites)
      ) {
        return current;
      }
      let next: ShellNotificationStore = {
        ...current,
        baselines: {
          ...current.baselines,
          seenListingUpdateIds: mergedListings,
          seenTableInviteIds: mergedInvites,
        },
      };
      if (prevListings && hasAddedId(prevListings, newListingIds)) {
        next = markSectionIfUnseen(next, "/market/my-market", pathnameRef.current);
      }
      if (prevInvites && hasAddedId(prevInvites, newInviteIds)) {
        next = markSectionIfUnseen(next, "/open-play/tables", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, updates, mutateStore]);

  // 5. League rank updates
  const activeSeasonId = useMemo(() => {
    const items = shellSeasons.data;
    if (!items || items.length === 0) return null;
    return (items.find((s) => s.state === "active") ?? items[0])?.id ?? null;
  }, [shellSeasons.data]);

  const leagueRankSignature = useQuery({
    queryKey: [
      "shell-league-ranks",
      owner?.accountId,
      owner?.sessionId,
      activeSeasonId,
    ],
    enabled: Boolean(owner && services && activeSeasonId),
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !activeSeasonId) return null;
      const bearer = await ownerBearer(services, owner);
      const rankRes = await services.api.ranks(
        bearer,
        { seasonId: activeSeasonId, limit: 100 },
        signal,
      );
      if (rankRes.status !== "success") return null;
      const parsedRanks = z
        .object({ items: z.array(rankItemSchema) })
        .safeParse(rankRes.data);
      if (!parsedRanks.success) return null;
      return parsedRanks.data.items
        .map(
          (item) => `${item.formatId}:${item.tier ?? ""}:${item.rating}`,
        )
        .sort()
        .join("|");
    },
  });

  useEffect(() => {
    if (!accountId || leagueRankSignature.data == null) return;
    const signature = leagueRankSignature.data;
    mutateStore((current) => {
      const prevSignature = current.baselines.leagueRankSignature;
      if (prevSignature === signature) return current;
      let next: ShellNotificationStore = {
        ...current,
        baselines: { ...current.baselines, leagueRankSignature: signature },
      };
      if (prevSignature !== undefined && signature !== prevSignature) {
        next = markSectionIfUnseen(next, "/league/season", pathnameRef.current);
      }
      return next;
    });
  }, [accountId, leagueRankSignature.data, mutateStore]);

  return useMemo(
    () => ({
      destinationNotifications: store.unseenDestinations,
      sectionNotifications: store.unseenSections,
      hasAccountNotification: false,
      accountCommandNotifications: EMPTY_ACCOUNT_COMMAND_NOTIFICATIONS,
    }),
    [store.unseenDestinations, store.unseenSections],
  );
}
