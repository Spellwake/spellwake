import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  queryOptions,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { enqueueMatchmakingAckSchema } from "@spellwake/application-contracts";
import { useSetAtom } from "jotai";
import { matchmakingMusic } from "../audio/matchmaking-music";
import { useAccount } from "../auth/AccountProvider";
import { READ_ATTEMPTS } from "../collection/connected-inventory";
import { ownerBearer, useDeckLibrary } from "../data/account";
import { toArtCropUrl } from "../data/scryfall-images";
import type { ManaColor } from "@spellwake/deck-box";
import type { PlayMode } from "../decks/deck-sources";
import {
  activeEntry,
  enqueueFailure,
  enqueueRequest,
  queueChoices,
  queueEntries,
  queueSeatCounts,
  searchTerms,
  type FindMatchSource,
  type MatchLength,
  type QueueEntry,
} from "./find-match";

/** Where a found match leads: the table, or its room if the seat could not be readied. */
export type Found =
  { to: "table"; roomId: string } | { to: "room"; roomId: string };

/** Total tries at readying the seat of a found match (handles 4-player cEDH revision contention). */
const READY_ATTEMPTS = 8;
const AVAILABILITY_STALE_MS = 5 * 60_000;

/**
 * Finding a match for one of the account's decks. The search is a queue entry
 * the server keeps; this reads it every two seconds while it waits. A match
 * is made as a room whose seats are not ready, so the seat is readied here
 * the moment the entry is matched and the player goes straight to the table.
 */
export function useConnectedFindMatch(
  mode: PlayMode,
  deck: { id: string; format: string },
  onFound: (found: Found) => void,
): FindMatchSource {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );
  const library = useDeckLibrary();
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = library;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  const saved = useMemo(
    () =>
      (library.data?.pages ?? [])
        .flatMap((page) => page.items)
        .find((item) => item.id === deck.id) ?? null,
    [library.data, deck.id],
  );

  const profiles = useQuery({
    queryKey: ["table-profiles", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    // Policy descriptors rarely change and are invalidated immediately on enqueue rejection.
    staleTime: AVAILABILITY_STALE_MS,
    refetchInterval: false,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to play.");
      const result = await services.api.tableProfiles(
        await ownerBearer(services, owner),
        owner.accountId,
        signal,
      );
      if (result.status !== "success") throw new Error("Rules unavailable.");
      return result.data.items;
    },
  });
  const refetchProfiles = profiles.refetch;
  const matchmaking = useMemo(
    () => (profiles.data ?? []).filter((profile) => profile.hasMatchmaking),
    [profiles.data],
  );
  const configurationsState = useQueries({
    queries: matchmaking.map((profile) =>
      queryOptions({
        queryKey: ["profile-configurations", owner?.accountId, profile.id],
        enabled: !!owner && !!services,
        // Descriptors rarely change and are invalidated immediately on enqueue rejection.
        staleTime: AVAILABILITY_STALE_MS,
        refetchInterval: false,
        retry: READ_ATTEMPTS - 1,
        queryFn: async ({ signal }: { signal: AbortSignal }) => {
          if (!owner || !services) throw new Error("Sign in to play.");
          const result = await services.api.profileConfigurations(
            await ownerBearer(services, owner),
            owner.accountId,
            profile.id,
            signal,
          );
          if (result.status !== "success")
            throw new Error("Rules unavailable.");
          return [profile.id, result.data.items] as const;
        },
      }),
    ),
    combine: (results) => ({
      failed: results.some((result) => result.isError),
      settled: results.every((result) => !result.isPending),
      entries: results.flatMap((result) => (result.data ? [result.data] : [])),
    }),
  });
  const configurations = useMemo(
    () => ({
      failed: configurationsState.failed,
      settled: configurationsState.settled,
      byProfile: new Map(configurationsState.entries),
    }),
    [configurationsState],
  );
  const hasCustomCards = saved?.hasCustomCards === true;
  const choices = useMemo(
    () =>
      saved && !hasCustomCards && !profiles.isPending && configurations.settled
        ? queueChoices(
            matchmaking,
            configurations.byProfile,
            saved.format.id,
            mode,
          )
        : hasCustomCards
          ? { single: [], three: [] }
          : null,
    [
      saved,
      hasCustomCards,
      profiles.isPending,
      configurations,
      matchmaking,
      mode,
    ],
  );
  const seatCounts = useMemo(
    () =>
      saved && !hasCustomCards && !profiles.isPending && configurations.settled
        ? queueSeatCounts(
            matchmaking,
            configurations.byProfile,
            saved.format.id,
            mode,
          )
        : hasCustomCards
          ? { single: null, three: null }
          : null,
    [
      saved,
      hasCustomCards,
      profiles.isPending,
      configurations,
      matchmaking,
      mode,
    ],
  );

  const [phase, setPhase] = useState<FindMatchSource["phase"]>("idle");
  const setMusic = useSetAtom(matchmakingMusic);
  const inQueue = phase === "searching" || phase === "found";
  useEffect(() => {
    if (!inQueue) return;
    setMusic({ phase: "searching" });
    return () => {
      setMusic((current) =>
        current?.phase === "searching" || current?.phase === "found" ? null : current,
      );
    };
  }, [inQueue, setMusic]);
  const [failure, setFailure] = useState<string | null>(null);
  const [ignoredClaimedRooms, setIgnoredClaimedRooms] = useState<
    ReadonlySet<string>
  >(() => new Set());
  const [search, setSearch] = useState<{
    intentId: string | null;
    since: number;
    terms: string | null;
    seatCount: number | null;
    length: MatchLength | null;
  } | null>(null);

  // The queue is read while a search runs, and once on opening: a search
  // started earlier and still waiting (or already claimed) is picked up where it stands.
  const readActiveQueueEntries = useCallback(
    async (signal?: AbortSignal) => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const collected = [];
      let cursor: string | null = null;
      for (let page = 0; page < 5; page += 1) {
        const read = await services.api.queueState(
          bearer,
          cursor,
          50,
          signal,
          search?.intentId,
        );
        if (read.status !== "success" || !Array.isArray(read.data["items"])) {
          throw new Error("Queue unavailable.");
        }
        const batch = queueEntries(read.data["items"]);
        collected.push(...batch);
        if (batch.some((e) => e.state === "queued" || e.state === "claimed")) {
          break;
        }
        const next = read.data["nextCursor"];
        if (typeof next !== "string" || next.length === 0) break;
        cursor = next;
      }
      return collected;
    },
    [owner, services, search?.intentId],
  );

  const queueKey = useMemo(
    () => ["matchmaking-queue", owner?.accountId, owner?.sessionId] as const,
    [owner?.accountId, owner?.sessionId],
  );
  const queue = useQuery({
    queryKey: [...queueKey, search?.intentId ?? null],
    gcTime: 0,
    enabled: !!owner && !!services,
    refetchInterval: phase === "searching" ? 2000 : false,
    queryFn: ({ signal }) => readActiveQueueEntries(signal),
  });
  const entry = useMemo(
    () =>
      queue.data
        ? activeEntry(queue.data, search?.intentId ?? null, ignoredClaimedRooms)
        : null,
    [queue.data, search?.intentId, ignoredClaimedRooms],
  );
  // Keep the recovered match length through handoff, without reading again
  // once the server has claimed the seat.
  const timingEntry = entry?.competitive ? entry.id : null;
  const timing = useQuery({
    queryKey: [
      "ranked-queue-timing",
      owner?.accountId,
      owner?.sessionId,
      timingEntry,
    ],
    enabled:
      !!services &&
      !!timingEntry &&
      phase === "searching" &&
      entry?.state === "queued",
    queryFn: ({ signal }) =>
      services && timingEntry
        ? services.rankedQueueTiming(timingEntry, signal)
        : null,
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
  }).data;
  const recovered =
    search?.terms === null && entry
      ? library.data?.pages
          .flatMap((page) => page.items)
          .find((item) => item.currentRevisionId === entry.deckRevisionId)
      : null;
  const recoveredSeatCount = useMemo(() => {
    if (!entry?.formatId || profiles.isPending || !configurations.settled) {
      return null;
    }
    const entryMode: PlayMode =
      entry.mode === "collection" ? "collection" : "open";
    const counts = queueSeatCounts(
      matchmaking,
      configurations.byProfile,
      entry.formatId,
      entryMode,
    );
    if (counts.single !== null && counts.three !== null) {
      return counts.single === counts.three ? counts.single : null;
    }
    return counts.single ?? counts.three;
  }, [entry, profiles.isPending, configurations, matchmaking]);
  useEffect(() => {
    if (
      phase === "idle" &&
      queue.isFetchedAfterMount &&
      !search &&
      (entry?.state === "queued" ||
        (entry?.state === "claimed" && entry.claimedRoomId))
    ) {
      setSearch({
        intentId: entry.intentId,
        since: Date.now(),
        terms: null,
        seatCount: null,
        length: null,
      });
      setPhase("searching");
    }
  }, [phase, search, entry, queue.isFetchedAfterMount]);

  // Matched: ready this seat in the match's room, then go to the table.
  const matchedRoom =
    (phase === "searching" || phase === "found") &&
    entry &&
    entry.state !== "queued"
      ? entry.claimedRoomId
      : null;
  const found = useRef(onFound);
  useEffect(() => {
    found.current = onFound;
  }, [onFound]);
  const freshSearchRef = useRef(false);
  freshSearchRef.current = search?.terms !== null;
  useEffect(() => {
    if (!matchedRoom || !owner || !services) return;
    let stopped = false;
    const wasFreshSearch = freshSearchRef.current;
    setPhase("found");
    void (async () => {
      let ready = false;
      let stale = false;
      for (let attempt = 0; attempt < READY_ATTEMPTS && !ready; attempt += 1) {
        try {
          const bearer = await ownerBearer(services, owner);
          const room = await services.api.roomEnrichedDetail(
            bearer,
            matchedRoom,
          );
          if (room.status === "fail") {
            stale = true;
            break;
          }
          if (room.status !== "success") continue;
          const roomState = room.data.room.state;
          const seat = room.data.slots.find(
            (slot) => slot.accountId === owner.accountId,
          );
          if (roomState === "closed" || !seat) {
            stale = true;
            break;
          }
          if (stopped) return;
          // A recovered claim may already be closed. Only cue a confirmed seat.
          setMusic((current) =>
            current?.phase === "searching" ? { phase: "found", roomId: matchedRoom } : current,
          );
          if (roomState === "started" || seat.ready) {
            ready = true;
          } else {
            const sent = await services.api.roomControl(
              bearer,
              matchedRoom,
              "ready",
              {
                requestId: crypto.randomUUID(),
                expectedRevision: room.data.room.revision,
              },
            );
            ready = sent.status === "success";
          }
        } catch {
          ready = false;
        }
        if (!ready && !stopped && attempt + 1 < READY_ATTEMPTS) {
          await new Promise((resolve) =>
            setTimeout(resolve, 50 + Math.floor(Math.random() * 120)),
          );
        }
      }
      if (stopped) return;
      if (stale) {
        setIgnoredClaimedRooms((prev) => new Set([...prev, matchedRoom]));
        setSearch(null);
        setPhase("idle");
        if (wasFreshSearch) {
          setFailure("That match closed before it could start. Try searching again.");
        }
        return;
      }
      setMusic(ready ? { phase: "loading", roomId: matchedRoom } : null);
      found.current({ to: ready ? "table" : "room", roomId: matchedRoom });
    })();
    return () => {
      stopped = true;
    };
  }, [matchedRoom, owner, services, setMusic]);

  const refetchQueue = queue.refetch;
  const find = useCallback(
    (length: MatchLength, ranked: boolean) => {
      if (!owner || !services || !saved) {
        setFailure("Save your deck and sign in before finding a match.");
        return;
      }
      if (!choices) {
        setFailure("Matchmaking options are still loading — try again in a moment.");
        void refetchProfiles();
        return;
      }
      if (saved.hasCustomCards) {
        setFailure(
          "Decks with custom cards are only playable in Open Play Friend Games or Quick Test vs. Bot.",
        );
        return;
      }
      const request = saved.currentRevisionId
        ? enqueueRequest({
            requestId: crypto.randomUUID(),
            mode,
            ranked,
            deckRevisionId: saved.currentRevisionId,
            choices: choices[length],
          })
        : null;
      if (!request) {
        setFailure(
          saved.currentRevisionId
            ? "This match isn’t available for this format."
            : "Save this deck before finding a match.",
        );
        return;
      }
      setFailure(null);
      setPhase("starting");
      void (async () => {
        try {
          const sent = await services.api.enqueueMatchmaking(
            await ownerBearer(services, owner),
            request,
          );
          if (sent.status === "success") {
            const ack = enqueueMatchmakingAckSchema.safeParse(
              sent.data["ack"] ?? sent.data,
            );
            const activeSeats = seatCounts?.[length] ?? null;
            setSearch({
              intentId: ack.success ? ack.data.intentId : null,
              since: Date.now(),
              terms: searchTerms(
                deck.format,
                length,
                ranked && mode === "collection",
                activeSeats,
              ),
              seatCount: activeSeats,
              length,
            });
            setPhase("searching");
            if (!ack.success) void refetchQueue();
            return;
          }
          if (sent.status === "fail" && "choice" in sent.data) {
            void refetchProfiles();
            for (const { profileId } of choices[length]) {
              void queryClient.invalidateQueries({
                queryKey: [
                  "profile-configurations",
                  owner.accountId,
                  profileId,
                ],
              });
            }
            setFailure(
              "This match option is no longer available. Please check your selection.",
            );
          } else {
            setFailure(
              sent.status === "fail"
                ? enqueueFailure(sent.data)
                : "Couldn’t start the search.",
            );
          }
        } catch {
          setFailure("Couldn’t start the search.");
        }
        setPhase("idle");
      })();
    },
    [
      owner,
      services,
      saved,
      choices,
      seatCounts,
      mode,
      deck.format,
      refetchQueue,
      refetchProfiles,
      queryClient,
    ],
  );

  const cancel = useCallback(async () => {
    if (!owner || !services) return false;
    setFailure(null);
    let target = entry;
    // Handle cancellation before the first queue poll has completed so we never
    // leave an orphaned server-side queue entry running after leaving the scene.
    if (!target && search) {
      try {
        const latest = await readActiveQueueEntries();
        target = activeEntry(latest, search.intentId);
      } catch {
        setFailure("Couldn’t cancel the search.");
        return false;
      }
    }
    if (!target) {
      setSearch(null);
      setPhase((current) => (current === "found" ? current : "idle"));
      return true;
    }
    if (target.state !== "queued") {
      void refetchQueue();
      return false;
    }
    try {
      const sent = await services.api.cancelMatchmaking(
        await ownerBearer(services, owner),
        target.id,
        { requestId: crypto.randomUUID() },
      );
      // "Already reserved" means a match was made first: the next read finds it.
      if (sent.status === "success") {
        // Retire the acknowledged intent before idle recovery can see an older poll.
        const canceledIntent = target.intentId;
        await queryClient.cancelQueries({ queryKey: queueKey });
        queryClient.setQueriesData<QueueEntry[]>(
          { queryKey: queueKey },
          (rows) => rows?.filter((row) => row.intentId !== canceledIntent),
        );
        setSearch(null);
        setPhase("idle");
        void refetchQueue();
        return true;
      } else setFailure("Couldn’t cancel the search.");
    } catch {
      setFailure("Couldn’t cancel the search.");
    }
    void refetchQueue();
    return false;
  }, [
    owner,
    services,
    entry,
    search,
    readActiveQueueEntries,
    refetchQueue,
    queryClient,
    queueKey,
  ]);

  return {
    lengths: choices && {
      single: choices.single.length > 0,
      three: choices.three.length > 0,
    },
    seatCounts,
    searchingSeatCount:
      search?.seatCount ?? timing?.seats ?? recoveredSeatCount,
    searchingLength:
      search?.length ??
      (timing?.structure === "bo3"
        ? "three"
        : timing?.structure === "bo1"
          ? "single"
          : null),
    recoveredDeck: recovered
      ? {
          name: recovered.name,
          format: recovered.format,
          appearance: {
            colors: (recovered.colorIdentity ?? []) as readonly ManaColor[],
            faceArt:
              recovered.faceCard?.kind === "official"
                ? toArtCropUrl(recovered.faceCard.artUrl)
                : null,
          },
        }
      : null,
    waitEstimate: timing?.estimate ?? null,
    phase,
    since: search
      ? Math.min(search.since, timing?.since ?? search.since)
      : null,
    terms: search?.terms ?? null,
    failure,
    unavailableReason: hasCustomCards
      ? "Custom cards require a table"
      : !choices?.single.length &&
          !choices?.three.length &&
          (profiles.isError || configurations.failed || library.isError)
        ? "Matchmaking unavailable"
        : !saved && !library.isPending && !hasNextPage
          ? "Save your deck first"
          : undefined,
    find,
    cancel,
  };
}
