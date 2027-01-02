import { expandTargetPage, readContinuations, type TargetPrefix } from "./target-pages";
import { appendLoadedPrices, expandPricePages, readNextPricePage, type LoadedPrices } from "./price-pages";
import { findActionOffer } from "./mana-allocation";
import { requiresCommittedManaBeforeDraft, type StagedManaTap } from "./staged-mana";
import { customMatchPrint } from "./match-prints";
import { useMatchPrints } from "./use-match-prints";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { lobbyOpening, reservedOpening } from "./opening-roll";
import { useTableLineup } from "./table-lineup";
import { currentObject, canFollowPayment, continuePayment, paymentBatch, paymentOffer, paymentTaps, plannedColor } from "./automatic-payment";
import { formatBotName, isGenericBotName } from "../lib/bot-names";
import { samePlayerBasis, type ActiveSessionResponse } from "@spellwake/application-contracts";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { developerAccessOptions, developerScope, revokeDeveloperAccess } from "./developer-access";
import { useAtomValue } from "jotai";
import {
  identifierSchema,
  validPlayerManaQuote,
  type PlayerManaQuoteRequest,
  validPlayerCombatProbe,
  type PlayerCombatProbeRequest,
  validPlayerDecisionProbe,
  type PlayerDecisionProbeRequest,
  matchDetailSchema,
  gamePageSchema,
  decisionPageSchema,
  type AppearanceSelection,
  type CustomCardRevisionView,
  type PlayerChoiceQuery,
  validPlayerChoicePage,
  type PlayerCursor,
  type PlayerSnapshot,
  type RoomGameHandoff,
} from "@spellwake/application-contracts";
import { seatAppearanceMap, seatPetIds, useSeatBadges } from "./use-seat-presentation";
import {
  parseSeatTurnClocks,
  resolveMatchSeatTurnClocks,
} from "./seat-turn-clock";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { friendlyFailMessage } from "../lib/friendly-errors";
import {
  acquireCustomArtUrl,
  releaseCustomArtUrl,
} from "../data/custom-art-cache";
import {
  BAKED_CARD_WIDTH,
  buildCustomCardFrameInput,
  computePrintingVisualSignature,
  getOrBakeCustomCardFaceUrl,
  isFlippableTwoFaceLayout,
  makeBakedCardKey,
  readBakedCustomCardUrl,
  readStoredPrintingAndSet,
  createDefaultPrintingFromRevision,
} from "../routes/custom-cards/custom-sets-store";
import type { StudioDraftFace } from "../custom-cards/studio-draft";
import { mapCastOffers } from "./cast-draft";
import {
  gameResult,
  gameRow,
  looksFinished,
  type GameRow,
} from "./game-result";
import { confirmSideboardReply } from "./sideboard";
import { useConnectedSideboard } from "./connected-sideboard";
import {
  gameRows,
  ownDecisions,
  seriesStanding,
  type SeriesStanding,
} from "./match-series";
import { matchPreferences, readPreferences } from "./table-panels";
import type {
  MatchActionCommand,
  MatchChatEntry,
  MatchConnectionState,
  MatchSeries,
  MatchSource,
} from "./match-sources";
import { canReopenStream, streamWatchdog, waitToReconnect, HEARTBEAT_STALE_MS } from "./connection-heartbeat";
import { coversBasis, sameView, staleSnapshot, waitingOnTable } from "./snapshot-progress";
import { catchUpFinalView } from "./terminal-snapshot";
import {
  checkConnectedView,
  recoverConnectedMatch,
  syncAcceptedCommandView,
  type AwaitingViewHandle,
} from "./connected-match-recovery";
import {
  MovementReconciler,
  movementFrameForDisplay,
  type MovementDeliveryKind,
  type ReconciledMovementFrame,
} from "./movement-reconciler";

type ActiveGameTarget = {
  matchId: string | null;
  gameId: string;
  contextId: string;
};

type MatchLookup =
  | ActiveGameTarget
  | { matchId: string; reserved: string }
  | { matchId: string; canceled: true }
  | null;

function isUuid(value: string | null | undefined): value is string {
  return typeof value === "string" && identifierSchema.safeParse(value).success;
}

/**
 * Connects `/match` to the live Spellwake game server:
 * - Resolves `(matchId, gameId, contextId)` from direct URL params, a `?room=`
 *   lobby handoff (`/v1/rooms/{room}/game`), or the account's latest active match.
 * - Loads initial snapshot via `/v1/games/{game}/view`, then subscribes to
 *   `/v1/games/{game}/stream` with automatic cursor reconnect (`/reconnect`).
 * - Resolves card art via `/v1/catalogue/metadata` (Scryfall URLs), seat names,
 *   and match chat.
 */
export function useConnectedMatch(
  params: {
    gameId?: string | null;
    contextId?: string | null;
    matchId?: string | null;
    roomId?: string | null;
  },
  onLeave: () => void,
): MatchSource {
  const { state, services } = useAccount();
  const viewerName = useAccountSummary().data?.username;
  // Kept the same from one render to the next: the live connection below
  // restarts whenever the owner or the game it follows changes.
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );

  const directTarget = useMemo(
    (): ActiveGameTarget | null =>
      isUuid(params.gameId) && isUuid(params.contextId)
        ? {
            matchId: isUuid(params.matchId) ? params.matchId : null,
            gameId: params.gameId,
            contextId: params.contextId,
          }
        : null,
    [params.gameId, params.contextId, params.matchId],
  );

  // Resolve from room handoff when arriving from Lobby.
  const roomHandoff = useQuery<RoomGameHandoff | null>({
    queryKey: ["match-room-handoff", owner?.accountId, params.roomId],
    enabled: !!owner && !!services && !directTarget && isUuid(params.roomId),
    refetchInterval: (query) => {
      const data = query.state.data;
      if (data?.state === "admitted" && (data.game?.contextId || data.game?.state === "canceled")) return false;
      return 1500;
    },
    queryFn: async ({ signal }): Promise<RoomGameHandoff | null> => {
      if (!owner || !services || !isUuid(params.roomId)) return null;
      const res = await services.api.roomGame(
        await ownerBearer(services, owner),
        params.roomId,
        signal,
      );
      if (res.status === "error") throw new Error("Could not read room handoff.");
      return res.status === "success" ? res.data : null;
    },
  });

  // Resolve an explicit `?match=` param or discover the account's latest active match/game.
  const explicitMatchId = isUuid(params.matchId) ? params.matchId : null;
  const latestMatch = useQuery<MatchLookup>({
    queryKey: [
      "match-latest-active",
      owner?.accountId,
      owner?.sessionId,
      explicitMatchId,
    ],
    enabled: !!owner && !!services && !directTarget && !isUuid(params.roomId),
    // A failed read is not an empty list. Retain the last good target on
    // refetch and keep looking for the same match through a network outage.
    retry: 2,
    refetchInterval: ({ state }) =>
      state.status === "error" ? 8000 : state.data && "reserved" in state.data ? 1600 : false,
    queryFn: async ({ signal }): Promise<MatchLookup> => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      let matchId = explicitMatchId;
      if (!matchId) {
        const listRes = await services.api.matches(bearer, null, 20, signal);
        if (listRes.status !== "success") throw new Error("Could not load matches.");
        const items = Array.isArray(listRes.data["items"])
          ? (listRes.data["items"] as Array<Record<string, unknown>>)
          : [];
        const active =
          items.find(
            (m) => m["state"] === "active" || m["state"] === "in_progress" || m["state"] === "ready",
          ) ?? items[0];
        matchId =
          active && typeof active["id"] === "string" ? active["id"] : null;
      }
      if (!matchId) return null;
      const gamesRes = await services.api.matchGames(
        bearer,
        matchId,
        null,
        10,
        signal,
      );
      if (gamesRes.status === "fail") return null;
      if (gamesRes.status !== "success") throw new Error("Could not load match games.");
      const games = Array.isArray(gamesRes.data["items"])
        ? (gamesRes.data["items"] as Array<Record<string, unknown>>)
        : [];
      const only = games.length === 1 ? games[0] : undefined;
      if (only?.["state"] === "canceled" && typeof only["id"] === "string") {
        // Other no-contests can also cancel a reservation. Confirm the
        // cause before showing a loading timeout on a late reconnect.
        const load = await services.openingLoad?.(only["id"], 0, signal);
        if (load?.canceled) return { matchId, canceled: true };
      }
      // No playable context exists while a participant is choosing a starter.
      const reserved = games.find((row) => row["state"] === "reserved");
      if (reserved && typeof reserved["id"] === "string" &&
          !games.some((row) => row["state"] === "active"))
        return { matchId, reserved: reserved["id"] };
      const game =
        games.find(
          (g) => g["state"] === "active" && typeof g["contextId"] === "string",
        ) ?? games.find((g) => typeof g["contextId"] === "string");
      if (
        !game ||
        typeof game["id"] !== "string" ||
        typeof game["contextId"] !== "string"
      )
        return null;
      return { matchId, gameId: game["id"], contextId: game["contextId"] };
    },
  });

  // The game this page arrived at. A match of several games moves on from it.
  const arrived: ActiveGameTarget | null = useMemo(() => {
    if (directTarget) return directTarget;
    if (
      roomHandoff.data?.state === "admitted" &&
      roomHandoff.data.game?.contextId
    ) {
      return {
        matchId: roomHandoff.data.matchId,
        gameId: roomHandoff.data.game.id,
        contextId: roomHandoff.data.game.contextId,
      };
    }
    return latestMatch.data && "contextId" in latestMatch.data ? latestMatch.data : null;
  }, [directTarget, roomHandoff.data, latestMatch.data]);
  const [followed, setFollowed] = useState<ActiveGameTarget | null>(null);
  const target =
    followed && followed.matchId === arrived?.matchId ? followed : arrived;

  const [seatAppearances, setSeatAppearances] = useState<ReadonlyMap<string, AppearanceSelection>>(new Map());
  const seatPets = useMemo(() => seatPetIds(seatAppearances), [seatAppearances]);
  const [baseSnapshot, setSnapshot] = useState<PlayerSnapshot | null>(null);
  const [prefix, setPrefix] = useState<TargetPrefix | null>(null);
  const [loadedPrices, setLoadedPrices] = useState<{base: PlayerSnapshot; bySource: ReadonlyMap<string, LoadedPrices>} | null>(null);
  const [loadingPrices, setLoadingPrices] = useState(false);
  const priceLoadRef = useRef<AbortController | null>(null);
  const [expanded, setExpanded] = useState<{base:PlayerSnapshot; view:PlayerSnapshot} | null>(null);
  const focusTargets = useCallback((next: TargetPrefix | null) => {
    setPrefix(prev => JSON.stringify(prev) === JSON.stringify(next) ? prev : next);
  }, []);
  const pricedSnapshot = useMemo(
    () => baseSnapshot && loadedPrices && loadedPrices.base === baseSnapshot
      ? expandPricePages(baseSnapshot, loadedPrices.bySource)
      : baseSnapshot,
    [baseSnapshot, loadedPrices],
  );
  const snapshot = expanded && expanded.base === pricedSnapshot ? expanded.view : pricedSnapshot;
  useEffect(() => {
    priceLoadRef.current?.abort();
    priceLoadRef.current = null;
    setLoadingPrices(false);
    setLoadedPrices(null);
  }, [baseSnapshot]);
  const loadMorePrices = useCallback((source: string) => {
    if (!baseSnapshot || !owner || !services) return;
    const active = loadedPrices && loadedPrices.base === baseSnapshot ? loadedPrices.bySource.get(source) : undefined;
    if (active?.done) return;
    if (!active && !baseSnapshot.castOffers?.some(offer => offer.source === source && offer.hasMorePrices)) return;
    priceLoadRef.current?.abort();
    const controller = new AbortController();
    priceLoadRef.current = controller;
    setLoadingPrices(true);
    void readNextPricePage(
      baseSnapshot,
      source,
      active ? active.cursor : null,
      async (request, abort) => {
        const response = await services.api.gamePricePage(await ownerBearer(services, owner), request, abort);
        return response.status === "success" ? response.data : null;
      },
      controller.signal,
    ).then(result => {
      if (controller.signal.aborted || !result) return;
      setLoadedPrices(current => {
        const bySource = new Map(current && current.base === baseSnapshot ? current.bySource : []);
        bySource.set(source, appendLoadedPrices(bySource.get(source), source, result));
        return { base: baseSnapshot, bySource };
      });
    }).catch(() => {
      if (!controller.signal.aborted) setCommandError("Couldn’t load more prices. Try again.");
    }).finally(() => {
      if (priceLoadRef.current === controller) {
        priceLoadRef.current = null;
        setLoadingPrices(false);
      }
    });
  }, [baseSnapshot, loadedPrices, owner, services]);
  const priceOrigin = useCallback((source: string, optionId: string) => (
    loadedPrices && loadedPrices.base === baseSnapshot
      ? loadedPrices.bySource.get(source)?.origins.get(optionId)
      : undefined
  ), [baseSnapshot, loadedPrices]);
  const latestSnapshot = useRef<PlayerSnapshot | null>(null);
  const movementReconcilerRef = useRef<MovementReconciler | null>(null);
  if (!movementReconcilerRef.current) {
    movementReconcilerRef.current = new MovementReconciler();
  }
  const [movementFrame, setMovementFrame] = useState<ReconciledMovementFrame | null>(null);
  const latestMovementFrameRef = useRef<ReconciledMovementFrame | null>(null);
  const submitting = useRef(false);
  const awaitingView = useRef<AwaitingViewHandle | null>(null);
  const unmountController = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    unmountController.current = controller;
    return () => {
      controller.abort();
      if (unmountController.current === controller) {
        unmountController.current = null;
      }
      awaitingView.current?.controller.abort();
      awaitingView.current = null;
    };
  }, []);
  // A direct read, reconnect and stream can complete in any order.
  // Route every incoming snapshot through the single unified MovementReconciler.
  const receiveSnapshot = useCallback(
    (next: PlayerSnapshot, delivery: MovementDeliveryKind = "live") => {
      const previous = latestSnapshot.current;
      if (previous && staleSnapshot(previous, next)) return previous;
      const frame = movementReconcilerRef.current!.reconcile(next, { delivery });
      if (!frame.applied) return previous ?? next;
      latestSnapshot.current = next;
      latestMovementFrameRef.current = frame;
      setSnapshot(next);
      setMovementFrame(prior => movementFrameForDisplay(prior, frame));
      const pending = awaitingView.current;
      if (pending && coversBasis(next, pending.basis)) {
        pending.onCovered?.();
        pending.controller.abort();
      }
      return next;
    },
    [],
  );
  const [lastServerSyncAtMs, setLastServerSyncAtMs] = useState(Date.now);
  const [supersededGame, setSupersededGame] = useState<string | null>(null);
  const [connectionState, setConnectionState] =
    useState<MatchConnectionState>("connecting");
  const [developerConnection, setDeveloperConnection] = useState(0);
  const [reconnectEpoch, setReconnectEpoch] = useState(0);
  const reconnect = useCallback(() => {
    cursorRef.current = null;
    connectionStateRef.current = "reconnecting";
    setCommandError(null);
    setConnectionState("reconnecting");
    setReconnectEpoch((epoch) => epoch + 1);
  }, []);
  const connectionStateRef = useRef<MatchConnectionState>("connecting");
  connectionStateRef.current = connectionState;
  const [sending, setSending] = useState(false);
  const [acceptedView, setAcceptedView] = useState<
    Pick<PlayerSnapshot, "basis" | "viewerSeatId"> | null
  >(null);
  // An accepted action must not become clickable again if the follow-up
  // read failed. The stream or reconnect will clear this on the next view.
  const commandPending = sending || Boolean(
    snapshot && acceptedView && staleSnapshot(acceptedView, snapshot),
  );
  const [commandError, setCommandError] = useState<string | null>(null);
  const cursorRef = useRef<PlayerCursor | null>(null);

  // The game's stream only carries the table. How a game came out is in the
  // match's own record, read once the table shows there is something to read.
  const tableLooksFinished = snapshot !== null && looksFinished(snapshot);
  const finishedGame = useQuery<GameRow | null>({
    queryKey: [
      "match-game-result",
      owner?.accountId,
      target?.matchId,
      target?.gameId,
    ],
    enabled: !!owner && !!services && !!target?.matchId && snapshot !== null,
    refetchInterval: (query) =>
      query.state.data
        ? false
        : tableLooksFinished || connectionState !== "live"
          ? 2000
          : 12000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !target?.matchId) return null;
      const res = await services.api.matchGames(
        await ownerBearer(services, owner),
        target.matchId,
        null,
        10,
        signal,
      );
      if (res.status !== "success" || !Array.isArray(res.data["items"]))
        return null;
      const row = gameRow(res.data["items"], target.gameId);
      return row && row.state !== "reserved" && row.state !== "active"
        ? row
        : null;
    },
  });
  const result = useMemo(
    () =>
      finishedGame.data && snapshot
        ? gameResult(finishedGame.data, snapshot)
        : null,
    [finishedGame.data, snapshot],
  );
  const finished = result !== null;
  const readResult = finishedGame.refetch;

  // One game of several: where the match stands, and what the next game
  // waits on. Read again until the match is decided or the next game is dealt.
  const seatCount = snapshot?.players.length ?? 0;
  const standingQuery = useQuery<{
    standing: SeriesStanding | null;
    settled: boolean;
  }>({
    queryKey: [
      "match-series",
      owner?.accountId,
      target?.matchId,
      target?.gameId,
      seatCount,
    ],
    enabled: finished && !!owner && !!services && !!target?.matchId,
    refetchInterval: (query) => (query.state.data?.settled ? false : 2000),
    queryFn: async ({ signal }) => {
      // Throw on incomplete polls so a transient outage keeps the prior decision and draft.
      const unread = new Error("Couldn’t read match progress.");
      if (!owner || !services || !target?.matchId) throw unread;
      const bearer = await ownerBearer(services, owner);
      const [detailRes, gamesRes, decisionsRes] = await Promise.all([
        services.api.matchDetail(bearer, target.matchId, signal),
        services.api.matchGames(bearer, target.matchId, null, 10, signal),
        services.api.matchDecisions(bearer, target.matchId, null, 20, signal),
      ]);
      const detail =
        detailRes.status === "success"
          ? matchDetailSchema.safeParse(detailRes.data)
          : null;
      if (!detail?.success) throw unread;
      if (detail.data.match.structure === "bo1")
        return { standing: null, settled: true };
      if (gamesRes.status !== "success" || decisionsRes.status !== "success") throw unread;
      const games = gamePageSchema.parse(gamesRes.data);
      const decisions = decisionPageSchema.parse(decisionsRes.data);
      if (
        games.matchId !== target.matchId ||
        decisions.matchId !== target.matchId ||
        games.accountId !== owner.accountId ||
        decisions.accountId !== owner.accountId
      ) throw unread;
      const standing = seriesStanding(
        detail.data,
        gameRows(games.items),
        ownDecisions(decisions.items),
        target.gameId,
        seatCount,
      );
      if (!standing) throw unread;
      return { standing, settled: standing.next.kind === "over" };
    },
  });
  const standing = standingQuery.data?.standing ?? null;

  // The next game has been dealt: this page follows the match to it.
  const started = standing?.next.kind === "started" ? standing.next : null;
  const matchId = target?.matchId ?? null;
  useEffect(() => {
    if (!started || !matchId) return;
    cursorRef.current = null;
    latestSnapshot.current = null;
    movementReconcilerRef.current?.reset();
    setSnapshot(null);
    setMovementFrame(null);
    setSeatAppearances(new Map());
    setConnectionState("connecting");
    setFollowed({
      matchId,
      gameId: started.gameId,
      contextId: started.contextId,
    });
  }, [started, matchId]);

  const deciding = standing?.next.kind === "deciding" ? standing.next : null;
  const [answer, setAnswer] = useState<{
    decisionId: string;
    state: "pending" | "failed";
  } | null>(null);
  const refetchStanding = standingQuery.refetch;
  const answerWith = useCallback(
    async (selectedRevisionId: string): Promise<boolean> => {
      if (!owner || !services || !deciding) return false;
      setAnswer({ decisionId: deciding.decisionId, state: "pending" });
      let taken: boolean;
      try {
        taken = await confirmSideboardReply(
          {
            requestId: crypto.randomUUID(),
            decisionId: deciding.decisionId,
            expectedRevision: deciding.matchRevision,
            selectedRevisionId,
          },
          async command => (await services.api.betweenGameReply(
            await ownerBearer(services, owner), command,
          )).status,
          async () => {
            const fresh = await refetchStanding();
            const next = fresh.data?.standing?.next;
            return !fresh.isError && next?.kind === "deciding" ? next : null;
          },
        );
      } catch {
        taken = false;
      }
      if (taken) await refetchStanding();
      // Not taken, the time still runs and the same deck is kept at its end.
      setAnswer(
        taken ? null : { decisionId: deciding.decisionId, state: "failed" },
      );
      return taken;
    },
    [owner, services, deciding, refetchStanding],
  );
  const { revisionId: deckRevisionId, sideboard } = useConnectedSideboard({
    decisionId: deciding?.decisionId ?? null,
    answer: answerWith,
  });
  const ready = useCallback(async () => {
    if (deckRevisionId) await answerWith(deckRevisionId);
  }, [answerWith, deckRevisionId]);

  const series = useMemo((): MatchSeries | null => {
    if (!standing) return null;
    const { gameNumber, score, next } = standing;
    if (next.kind === "over") return { gameNumber, score, next };
    if (next.kind !== "deciding")
      return { gameNumber, score, next: { kind: "waiting" } };
    const mine = answer?.decisionId === next.decisionId ? answer.state : null;
    return {
      gameNumber,
      score,
      next: {
        kind: "deciding",
        deadlineAt: next.deadlineAt,
        ready: deckRevisionId ? () => void ready() : null,
        readyPending: mine === "pending",
        readyFailed: mine === "failed",
        sideboard,
      },
    };
  }, [standing, answer, deckRevisionId, ready, sideboard]);

  // Initial view load + live SSE stream with automatic reconnect.
  useEffect(() => {
    // Final views are read separately when the result beats the last frame.
    if (!owner || !services || !target || finished) return;
    const abort = new AbortController();
    let stopped = false;
    if (import.meta.env.DEV) setDeveloperConnection(current => current + 1);
    setConnectionState(latestSnapshot.current ? "reconnecting" : "connecting");

    const confirmActivity = () => {
      if (stopped || abort.signal.aborted) return;
      setLastServerSyncAtMs(Date.now());
      setConnectionState("live");
    };

    // Lock input synchronously when a stale stream is dropped. The result
    // check below can itself be waiting for the phone to reconnect.
    const reconnecting = () => {
      if (stopped || abort.signal.aborted) return;
      if (import.meta.env.DEV && connectionStateRef.current === "live") {
        setDeveloperConnection(current => current + 1);
      }
      connectionStateRef.current = "reconnecting";
      setConnectionState("reconnecting");
    };

    const runLoop = async () => {
      let attempt = 0;
      while (!stopped && !abort.signal.aborted) {
        try {
          const bearer = await ownerBearer(services, owner);
          const status = await recoverConnectedMatch({
            api: services.api,
            bearer,
            signal: abort.signal,
            target,
            current: () => latestSnapshot.current,
            cursor: cursorRef.current,
            discardCursor: (rejected) => {
              if (cursorRef.current === rejected) cursorRef.current = null;
            },
            publish: (view, cursor) => {
              receiveSnapshot(
                view,
                cursorRef.current || latestSnapshot.current ? "reconnect" : "live",
              );
              cursorRef.current = cursor;
              confirmActivity();
            },
          });
          if (stopped || abort.signal.aborted) return;
          if (status === "superseded") {
            setSupersededGame(target.gameId);
            setConnectionState("ended");
            if (target.matchId) await readResult({ cancelRefetch: false });
            return;
          }
          if (status === "ended") {
            // A refused cursor can be older than the seat. Only a fresh
            // read can confirm that the seat itself is no longer available.
            if (!cursorRef.current) {
              if (target.matchId) await readResult({ cancelRefetch: false });
              if (!stopped && !abort.signal.aborted) setConnectionState("ended");
              return;
            }
            cursorRef.current = null;
          }
          if (status === "live") {
            const stream = new AbortController();
            const signal = AbortSignal.any([abort.signal, stream.signal]);
            const watchdog = streamWatchdog(() => {
              reconnecting();
              stream.abort();
            }, HEARTBEAT_STALE_MS, document);
            const activity = () => {
              if (signal.aborted) return;
              attempt = 0;
              watchdog.reset();
              confirmActivity();
            };
            const streamRes = await services.api.gameStream(
              bearer,
              target.gameId,
              target.contextId,
              cursorRef.current,
              (frame) => {
                if (stopped || signal.aborted) return;
                if (frame.kind === "gap") {
                  // Reopen from a full snapshot. The cursor in a gap is the
                  // request we could not resume, not a successfully seen frame.
                  reconnecting();
                  cursorRef.current = null;
                  stream.abort();
                  return;
                }
                const checked = checkConnectedView(
                  target, latestSnapshot.current, cursorRef.current, frame.snapshot, frame.cursor,
                );
                // A command read can beat its stream frame.
                if (checked === "stale") return;
                if (checked === "invalid") {
                  reconnecting();
                  stream.abort();
                  return;
                }
                setSeatAppearances(seatAppearanceMap(frame.presentation));
                receiveSnapshot(frame.snapshot, "stream");
                cursorRef.current = frame.cursor;
                activity();
              },
              signal,
              activity,
            ).finally(watchdog.stop);
            if (stopped || abort.signal.aborted) return;
            if (!stream.signal.aborted && streamRes.status === "fail") {
              if (!canReopenStream(streamRes.data)) {
                // Let the result read and a fresh seat view distinguish a
                // retired stream from a retired game.
                reconnecting();
              }
              // A peer may have acted during stream authorization. Re-read
              // the same seat's view without reissuing either player's command.
              cursorRef.current = null;
            }
          }
        } catch {
          if (stopped || abort.signal.aborted) return;
        }
        reconnecting();
        // A completed game's stream can close before the next result poll.
        // Honor the match record before trying to reopen a retired game.
        if (latestSnapshot.current && target.matchId) {
          const row = await readResult({ cancelRefetch: false });
          if (stopped || abort.signal.aborted || row.data) return;
        }
        attempt += 1;
        // No board to preserve on a cold start. Offer the existing Retry
        // and Tables actions instead of leaving an endless loading screen.
        if (!latestSnapshot.current && attempt >= 3) {
          setConnectionState("ended");
          return;
        }
        const baseDelay = Math.min(8000, 800 * attempt);
        const jitteredDelay = Math.max(400, Math.round(baseDelay * (0.5 + Math.random())));
        await waitToReconnect(abort.signal, jitteredDelay, window);
      }
    };

    void runLoop();
    return () => {
      stopped = true;
      abort.abort();
    };
  }, [owner, services, target, finished, receiveSnapshot, readResult, reconnectEpoch]);

  // Retiring the stream does not guarantee delivery of the last board. Cancel
  // synchronously on owner or game changes, even if a read ignores its signal.
  const terminalRow = finished ? finishedGame.data : null;
  useLayoutEffect(() => {
    if (!owner || !services || !target || !terminalRow) return;
    const controller = new AbortController();
    void catchUpFinalView({
      target,
      row: terminalRow,
      signal: controller.signal,
      current: () => latestSnapshot.current,
      read: async signal => {
        const bearer = await ownerBearer(services, owner);
        signal.throwIfAborted();
        return services.api.gameView(bearer, target.gameId, target.contextId, signal);
      },
      pause: delay => waitToReconnect(controller.signal, delay, window),
      receive: view => {
        receiveSnapshot(view);
        setLastServerSyncAtMs(Date.now());
      },
    });
    return () => controller.abort();
  }, [owner, services, target, terminalRow, receiveSnapshot, reconnectEpoch]);

  // A stream can stay open but miss the bot's reply between a command read
  // and the next event. Recover from the authoritative player view without
  // retrying the command, advancing a cursor or polling an actionable board.
  const waitingForUpdate = snapshot && !sending && !finished &&
    (commandPending || waitingOnTable(snapshot));
  const waitingRevision = waitingForUpdate ? snapshot?.basis.revision : null;
  const waitingEpoch = waitingForUpdate ? snapshot?.basis.epoch : null;
  useEffect(() => {
    if (!owner || !services || !target || waitingRevision == null) return;
    const base = latestSnapshot.current;
    if (!base || base.basis.gameId !== target.gameId) return;
    const controller = new AbortController();
    let delay = 2500;
    let timer: number;
    const recover = async () => {
      try {
        const bearer = await ownerBearer(services, owner);
        if (controller.signal.aborted) return;
        const view = await services.api.gameView(
          bearer, target.gameId, target.contextId,
          AbortSignal.any([controller.signal, AbortSignal.timeout(15000)]),
        );
        if (controller.signal.aborted) return;
        if (view.status === "success" && sameView(base, view.data)) {
          setLastServerSyncAtMs(Date.now());
          if (!staleSnapshot(base, view.data) && (
            view.data.basis.epoch !== waitingEpoch ||
            view.data.basis.revision !== waitingRevision
          )) {
            receiveSnapshot(view.data);
            return;
          }
        }
      } catch {
        // Let the existing connection indicator report prolonged outages.
      }
      if (controller.signal.aborted) return;
      delay = Math.min(30000, delay * 2);
      timer = window.setTimeout(recover, delay);
    };
    timer = window.setTimeout(recover, delay);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [owner, services, target, waitingRevision, waitingEpoch, receiveSnapshot]);

  const formats = useDeckFormats();

  // The opening needs seat portraits and the match-specific rank before
  // the first live game snapshot is available.
  const sessionMatch = target
    ? target.matchId
    : latestMatch.data?.matchId ?? explicitMatchId ??
      (roomHandoff.data?.state === "admitted" ? roomHandoff.data.matchId : null);
  const matchMetaQuery = useQuery({
    queryKey: ["match-meta", owner?.accountId, sessionMatch],
    enabled: !!owner && !!services && !!sessionMatch,
    staleTime: Infinity,
    retry: 3,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !sessionMatch) return null;
      const res = await services.api.matchDetail(
        await ownerBearer(services, owner),
        sessionMatch,
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Could not load match metadata.");
      }
      const parsed = matchDetailSchema.safeParse(res.data);
      return parsed.success ? parsed.data.match : null;
    },
  });

  // Resolve seat usernames, portraits, portrait seals, and live turn clocks from match seats.
  const seatsQuery = useQuery<Array<Record<string, unknown>>>({
    queryKey: ["match-seats", owner?.accountId, sessionMatch],
    enabled: !!owner && !!services && !!sessionMatch,
    staleTime: 2_000,
    refetchInterval: (query) => {
      if (connectionState !== "live") return false;
      const parsed = parseSeatTurnClocks(query.state.data);
      return parsed.size > 0 ? 1_000 : 2_000;
    },
    retry: 3,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !sessionMatch) return [];
      const res = await services.api.matchSeats(
        await ownerBearer(services, owner),
        sessionMatch,
        null,
        12,
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Could not load match seats.");
      }
      return Array.isArray(res.data["items"])
        ? (res.data["items"] as Array<Record<string, unknown>>)
        : [];
    },
  });

  const lineup = useTableLineup(target?.matchId ?? latestMatch.data?.matchId ?? explicitMatchId);
  const bots = useMemo(() => {
    const bySeat = new Map<string, { name: string; tier: string | null }>();
    for (const raw of seatsQuery.data ?? []) {
      if (raw["controllerKind"] !== "ai" && raw["isAi"] !== true) continue;
      const id = raw["seatId"] ?? raw["id"];
      if (typeof id !== "string") continue;
      const player = lineup?.seats.find((p) => p.controllerKind === "ai" && p.seatIndex === Number(raw["seatIndex"]));
      const tier = player?.aiTier ?? (typeof raw["aiTier"] === "string" ? raw["aiTier"] : null);
      const seed = typeof raw["lobbyParticipantId"] === "string" ? raw["lobbyParticipantId"] : id;
      const username = typeof raw["username"] === "string" ? raw["username"].trim() : null;
      const name = player?.username || (username && !isGenericBotName(username) ? username : formatBotName(seed, tier));
      bySeat.set(id, { name, tier });
    }
    return bySeat;
  }, [lineup, seatsQuery.data]);
  const seatBadges = useSeatBadges(seatsQuery.data, matchMetaQuery.data?.competitive === true, bots);

  const seatNames = useMemo(() => {
    const map = new Map<string, string>();
    const players = snapshot?.players ?? [];
    for (let i = 0; i < players.length; i += 1) {
      const p = players[i]!;
      if (p.seatId === snapshot?.viewerSeatId) {
        map.set(p.seatId, viewerName ?? "You");
      } else {
        // Seed initial opponent/bot name from the cached lobby lineup while seatsQuery resolves.
        const lineupSeat = lineup?.seats[i];
        if (lineupSeat?.username) {
          map.set(p.seatId, lineupSeat.username);
        }
      }
    }
    for (const raw of seatsQuery.data ?? []) {
      const seatId =
        typeof raw["seatId"] === "string"
          ? raw["seatId"]
          : typeof raw["id"] === "string"
            ? raw["id"]
            : null;
      if (!seatId) continue;
      const person = raw["person"] as { username?: unknown } | null;
      const username = person?.username ?? raw["username"];
      const bot = bots.get(seatId);
      if (bot) map.set(seatId, bot.name);
      else if (typeof username === "string" && username.trim()) map.set(seatId, username.trim());
    }
    return map;
  }, [snapshot?.players, snapshot?.viewerSeatId, seatsQuery.data, viewerName, bots, lineup]);

  const humanOpponents = useMemo(() => {
    const out: Array<{ accountId: string; username: string }> = [];
    const seen = new Set<string>();
    for (const raw of seatsQuery.data ?? []) {
      if (raw["controllerKind"] !== "human" || raw["isAi"] === true) continue;
      const accountId =
        typeof raw["accountId"] === "string" ? raw["accountId"] : null;
      if (!accountId || accountId === owner?.accountId || seen.has(accountId)) continue;
      seen.add(accountId);
      const person = raw["person"] as { username?: unknown } | null;
      const usernameRaw = person?.username ?? raw["username"];
      const username =
        typeof usernameRaw === "string" && usernameRaw.trim()
          ? usernameRaw.trim()
          : "Player";
      out.push({ accountId, username });
    }
    return out;
  }, [seatsQuery.data, owner?.accountId]);

  const cataloguePrints = useMatchPrints(snapshot?.visibleObjects);

  // Resolve revealed Open Play custom cards into rendered 300-DPI PNG blob URLs for 2D & 3D meshes.
  const customRevisionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const obj of snapshot?.visibleObjects ?? []) {
      if (obj.identity.kind === "known" && obj.identity.customCardRevisionId) {
        ids.add(obj.identity.customCardRevisionId);
      }
    }
    return [...ids].sort();
  }, [snapshot?.visibleObjects]);

  const [customFaceByRevisionId, setCustomFaceByRevisionId] = useState<
    ReadonlyMap<string, string>
  >(() => new Map());
  const customFaceBlobsRef = useRef<Map<string, string>>(new Map());
  const customMetadata = useRef(new Map<string, { layout: string; typeLine: string }>());
  const customFinishes = useRef(new Map<string, string>());
  const prints = useMemo(() => {
    if (!customFaceByRevisionId.size) return cataloguePrints;
    const combined = new Map(cataloguePrints);
    for (const [id, url] of customFaceByRevisionId) {
      if (id.endsWith(":1")) continue;
      const finish = customFinishes.current.get(id);
      const backUrl = customFaceByRevisionId.get(`${id}:1`) ?? null;
      if (finish || backUrl || customMetadata.current.has(id)) {
        combined.set(
          "custom:" + id,
          customMatchPrint(finish ?? "nonfoil", url, backUrl, customMetadata.current.get(id)),
        );
      }
    }
    return combined;
  }, [cataloguePrints, customFaceByRevisionId]);
  const customFaceLoadingRef = useRef<Set<string>>(new Set());
  const customSessionKeyRef = useRef<string>("");

  useEffect(() => {
    const nextSessionKey = target ? `${target.gameId}:${target.contextId}` : "";
    customSessionKeyRef.current = nextSessionKey;
    setCustomFaceByRevisionId(new Map());
    return () => {
      customSessionKeyRef.current = "";
      // Blob URLs are owned and cached persistently by baked-card-cache.ts;
      // drop match-local references without revoking shared cached URLs.
      customFaceBlobsRef.current.clear();
      customFinishes.current.clear();
      customMetadata.current.clear();
      customFaceLoadingRef.current.clear();
    };
  }, [target?.gameId, target?.contextId]);

  useEffect(() => {
    if (!owner || !services || !target || customRevisionIds.length === 0) return;
    const sessionKey = `${target.gameId}:${target.contextId}`;
    const missing = customRevisionIds.filter(
      (revId) =>
        !customFaceBlobsRef.current.has(revId) &&
        !customFaceLoadingRef.current.has(revId),
    );
    if (missing.length === 0) return;
    for (const revId of missing) {
      customFaceLoadingRef.current.add(revId);
      void (async () => {
        let frontArtPath: string | null = null;
        let backArtPath: string | null = null;
        try {
          const token = await ownerBearer(services, owner);
          const metaRes = await services.api.readRevealedMatchCustomCard(
            token,
            target.gameId,
            revId,
            target.contextId,
          );
          if (
            customSessionKeyRef.current !== sessionKey ||
            metaRes.status !== "success"
          ) {
            return;
          }
          const rev: CustomCardRevisionView = metaRes.data;
          const frontFace = rev.faces[0];
          if (!frontFace) return;
          customMetadata.current.set(revId, {
            layout: rev.layout,
            typeLine: rev.faces.map(face => face.typeLine).join(" // "),
          });
          const backFace = rev.faces[1] ?? null;
          const hasFlippableBack = Boolean(
            backFace && isFlippableTwoFaceLayout(rev.layout),
          );
          const { printing: local, customSet: storedSet } = readStoredPrintingAndSet(rev.customCardId);
          const storedPrinting = rev.primaryPrinting
            ? {
                ...(local ?? createDefaultPrintingFromRevision({
                  cardId: rev.customCardId,
                  visualFrameAccents: rev.visualFrameAccents,
                  flavorTexts: rev.flavorTexts,
                })),
                ...rev.primaryPrinting,
              }
            : local;
          if (storedPrinting) customFinishes.current.set(revId, storedPrinting.finish);
          const visualSignature = computePrintingVisualSignature(
            storedPrinting,
            storedSet,
          );

          // Fast path: reuse persisted baked card face images directly from IndexedDB/memory
          // without downloading raw artwork or running the Canvas compositor again.
          const frontKey = makeBakedCardKey(revId, 0, visualSignature);
          const backKey = hasFlippableBack
            ? makeBakedCardKey(revId, 1, visualSignature)
            : null;
          const [cachedFrontUrl, cachedBackUrl] = await Promise.all([
            readBakedCustomCardUrl(frontKey),
            backKey ? readBakedCustomCardUrl(backKey) : Promise.resolve(null),
          ]);
          if (customSessionKeyRef.current !== sessionKey) return;

          if (cachedFrontUrl && (!hasFlippableBack || cachedBackUrl)) {
            customFaceBlobsRef.current.set(revId, cachedFrontUrl);
            if (cachedBackUrl) {
              customFaceBlobsRef.current.set(`${revId}:1`, cachedBackUrl);
            }
            setCustomFaceByRevisionId(new Map(customFaceBlobsRef.current));
            return;
          }

          // Cache miss (e.g. opponent's custom card or unbaked revision): fetch art once,
          // build canonical CardFaceFrameInput, bake via @spellwake/card-renderer, and persist.
          const frontArtMeta = rev.art.find((a) => a.faceIndex === 0);
          const backArtMeta = rev.art.find((a) => a.faceIndex === 1);
          let resolvedFrontArtUrl: string | null = null;
          if (frontArtMeta?.hasArt) {
            frontArtPath = `/v1/games/${encodeURIComponent(target.gameId)}/custom-cards/${encodeURIComponent(revId)}/art/0?contextId=${encodeURIComponent(target.contextId)}`;
            resolvedFrontArtUrl = await acquireCustomArtUrl(
              services.api.origin,
              frontArtPath,
              token,
            );
          }
          let resolvedBackArtUrl: string | null = null;
          if (backFace && backArtMeta?.hasArt) {
            backArtPath = `/v1/games/${encodeURIComponent(target.gameId)}/custom-cards/${encodeURIComponent(revId)}/art/1?contextId=${encodeURIComponent(target.contextId)}`;
            resolvedBackArtUrl = await acquireCustomArtUrl(
              services.api.origin,
              backArtPath,
              token,
            );
          }
          if (customSessionKeyRef.current !== sessionKey) return;

          const toDraftFace = (
            face: NonNullable<typeof frontFace>,
            faceIndex: 0 | 1,
            artMeta: typeof frontArtMeta,
            artUrl: string | null,
          ): StudioDraftFace => ({
            name: face.name,
            manaCost: face.manaCost ?? null,
            typeLine: face.typeLine,
            oracleText: face.oracleText,
            flavorText: rev.flavorTexts[faceIndex] ?? "",
            power: face.power ?? null,
            toughness: face.toughness ?? null,
            loyalty: face.loyalty ?? null,
            defense: face.defense ?? null,
            colorIndicator: face.colorIndicator ?? null,
            frameAccent:
              rev.visualFrameAccents[faceIndex] ??
              rev.visualFrameAccents[0] ??
              "auto",
            artist: artMeta?.artist ?? "",
            artUrl,
            artBase64: null,
            artMimeType: null,
            copyFromRevisionId: artMeta?.hasArt ? revId : null,
            cropX: artMeta?.cropX ?? 0,
            cropY: artMeta?.cropY ?? 0,
            zoom: artMeta?.zoom ?? 1,
          });

          const draftFaces: StudioDraftFace[] = [
            toDraftFace(frontFace, 0, frontArtMeta, resolvedFrontArtUrl),
            ...(backFace
              ? [toDraftFace(backFace, 1, backArtMeta, resolvedBackArtUrl)]
              : []),
          ];

          const frontUrl =
            cachedFrontUrl ??
            (await getOrBakeCustomCardFaceUrl({
              cardId: rev.customCardId,
              revisionId: revId,
              faceIndex: 0,
              visualSignature,
              width: BAKED_CARD_WIDTH,
              input: buildCustomCardFrameInput({
                layout: rev.layout,
                rarity: rev.rarity,
                faces: draftFaces,
                faceIndex: 0,
                printing: storedPrinting,
                setCode: storedSet?.code ?? null,
                customSet: storedSet,
              }),
            }));
          if (customSessionKeyRef.current !== sessionKey) return;
          if (frontUrl) {
            customFaceBlobsRef.current.set(revId, frontUrl);
          }

          if (hasFlippableBack) {
            const backUrl =
              cachedBackUrl ??
              (await getOrBakeCustomCardFaceUrl({
                cardId: rev.customCardId,
                revisionId: revId,
                faceIndex: 1,
                visualSignature,
                width: BAKED_CARD_WIDTH,
                input: buildCustomCardFrameInput({
                  layout: rev.layout,
                  rarity: rev.rarity,
                  faces: draftFaces,
                  faceIndex: 1,
                  printing: storedPrinting,
                  setCode: storedSet?.code ?? null,
                  customSet: storedSet,
                }),
              }));
            if (customSessionKeyRef.current !== sessionKey) return;
            if (backUrl) {
              customFaceBlobsRef.current.set(`${revId}:1`, backUrl);
            }
          }

          setCustomFaceByRevisionId(new Map(customFaceBlobsRef.current));
        } catch {
          // Fallback to programmatic card text mesh in live-match-scene.
        } finally {
          customFaceLoadingRef.current.delete(revId);
          if (frontArtPath && services) {
            releaseCustomArtUrl(services.api.origin, frontArtPath);
          }
          if (backArtPath && services) {
            releaseCustomArtUrl(services.api.origin, backArtPath);
          }
        }
      })();
    }
  }, [owner, services, target, customRevisionIds]);

  // Match chat polling when matchId is available.
  const chatQuery = useQuery({
    retry: false,
    queryKey: ["match-chat", owner?.accountId, target?.matchId],
    enabled: !!owner && !!services && !!target?.matchId,
    // A last word after the game still arrives.
    refetchInterval: connectionState === "live" || finished ? 3000 : false,
    queryFn: async ({ signal }): Promise<MatchChatEntry[]> => {
      if (!owner || !services || !target?.matchId) return [];
      const res = await services.api.matchChat(
        await ownerBearer(services, owner),
        target.matchId,
        null,
        signal,
      );
      // A failed poll must not overwrite the last successful chat page.
      if (res.status !== "success" || !Array.isArray(res.data.items))
        throw new Error("Couldn’t refresh match chat.");
      const rawItems = res.data.items as Array<Record<string, unknown>>;
      return rawItems
        .filter(
          (item) =>
            typeof item["id"] === "string" && typeof item["body"] === "string",
        )
        .map((item) => {
          const senderId =
            typeof item["senderId"] === "string" ? item["senderId"] : "";
          const isMine = senderId === owner.accountId;
          return {
            id: item["id"] as string,
            senderId,
            senderName: isMine
              ? viewerName ?? "You"
              : typeof item["author"] === "string" && item["author"].length > 0
                ? item["author"]
                : typeof item["senderUsername"] === "string" &&
                    item["senderUsername"].length > 0
                  ? item["senderUsername"]
                  : "",
            body: item["body"] as string,
            sentAt: typeof item["sentAt"] === "string" ? item["sentAt"] : "",
            isMine,
          };
        })
        .sort((a, b) => a.sentAt.localeCompare(b.sentAt));
    },
  });

  const quoteMana = useCallback(
    async (request: PlayerManaQuoteRequest, signal: AbortSignal) => {
      const { basis } = request.command;
      if (!owner || !services || target?.gameId !== basis.gameId ||
          target.contextId !== basis.contextId || connectionStateRef.current !== "live") return null;
      const bearer = await ownerBearer(services, owner);
      if (signal.aborted || connectionStateRef.current !== "live") return null;
      const result = await services.api.gameManaQuote(bearer, request, signal);
      return !signal.aborted && connectionStateRef.current === "live" && result.status === "success" && validPlayerManaQuote(result.data, request)
        ? result.data.offer : null;
    },
    [owner, services, target?.gameId, target?.contextId],
  );

  const probeCombat = useCallback(
    async (request: PlayerCombatProbeRequest, signal: AbortSignal) => {
      const { basis } = request.command;
      if (!owner || !services || target?.gameId !== basis.gameId ||
          target.contextId !== basis.contextId || connectionStateRef.current !== "live") return null;
      const bearer = await ownerBearer(services, owner);
      if (signal.aborted || connectionStateRef.current !== "live") return null;
      const result = await services.api.gameCombatProbe(bearer, request, signal);
      return result.status === "success" && validPlayerCombatProbe(result.data, request)
        ? result.data : null;
    },
    [owner, services, target?.gameId, target?.contextId],
  );

  const probeDecision = useCallback(
    async (request: PlayerDecisionProbeRequest, signal: AbortSignal) => {
      const { basis } = request;
      if (!owner || !services || target?.gameId !== basis.gameId ||
          target.contextId !== basis.contextId || connectionStateRef.current !== "live") return null;
      const bearer = await ownerBearer(services, owner);
      if (signal.aborted || connectionStateRef.current !== "live") return null;
      const result = await services.api.gameDecisionProbe(bearer, request, signal);
      return result.status === "success" && validPlayerDecisionProbe(result.data, request)
        ? result.data : null;
    },
    [owner, services, target?.gameId, target?.contextId],
  );

  const pendingChat = useRef<{ account: string; match: string; body: string; requestId: string } | null>(null);
  const sendChat = useCallback(
    async (body: string): Promise<boolean> => {
      if (!owner || !services || !target?.matchId) return false;
      const trimmed = body.trim();
      if (!trimmed) return false;
      try {
        const prior = pendingChat.current;
        const attempt = prior && prior.account === owner.accountId &&
          prior.match === target.matchId && prior.body === trimmed
          ? prior
          : { account: owner.accountId, match: target.matchId, body: trimmed, requestId: crypto.randomUUID() };
        pendingChat.current = attempt;
        const res = await services.api.sendMatchChat(
          await ownerBearer(services, owner),
          target.matchId,
          { requestId: attempt.requestId, body: trimmed },
        );
        if (res.status !== "error" && pendingChat.current === attempt) pendingChat.current = null;
        if (res.status === "success") {
          void chatQuery.refetch();
          return true;
        }
        return false;
      } catch {
        return false;
      }
    },
    [owner, services, target?.matchId, chatQuery],
  );

  const autoTap = readPreferences(useAtomValue(matchPreferences)).autoTap;
  const castOffers = useMemo(() => snapshot?.castOffers
    ? mapCastOffers(snapshot.castOffers, autoTap) : undefined, [snapshot, autoTap]);

  useEffect(() => {
    if (!prefix || !pricedSnapshot || !owner || !services) {
      setExpanded(null);
      return;
    }
    const controller = new AbortController();
    const {signal} = controller;
    void readContinuations(pricedSnapshot, prefix, async (request, abort) => {
      const response = await services.api.gameTargetPage(await ownerBearer(services, owner), request, abort);
      return response.status === "success" ? response.data : null;
    }, plans => {
      const origins = prefix.price && loadedPrices?.base === baseSnapshot
        ? loadedPrices.bySource.get(prefix.price.source)?.origins
        : undefined;
      setExpanded({
        base: pricedSnapshot,
        view: expandTargetPage(pricedSnapshot, prefix.query, plans, prefix.price, origins),
      });
    }, signal)
      .catch(() => {
        if (!signal.aborted) setCommandError("Couldn’t load more targets. Choose the action again.");
      });
    return () => controller.abort();
  }, [prefix, pricedSnapshot, baseSnapshot, loadedPrices, owner, services]);

  const searchChoices = useCallback(
    async (request: PlayerChoiceQuery, text: string, signal: AbortSignal) => {
      if (!owner || !services || !target || !snapshot ||
        target.gameId !== request.basis.gameId || target.contextId !== request.basis.contextId) return null;
      const result = await services.api.gameChoices(
        await ownerBearer(services, owner), request, text, signal,
      );
      return result.status === "success" && validPlayerChoicePage(result.data, request, snapshot.viewerSeatId)
        ? result.data : null;
    },
    [owner, services, target, snapshot],
  );

  const queryClient = useQueryClient();
  const scope = import.meta.env.DEV && typeof window !== "undefined" && owner && services && target && snapshot
    ? developerScope({
        development: import.meta.env.DEV,
        pageOrigin: window.location.origin,
        apiOrigin: services.api.origin,
        accountId: owner.accountId,
        sessionId: owner.sessionId,
        gameId: target.gameId,
        contextId: target.contextId,
        viewerSeatId: snapshot.viewerSeatId,
        connection: developerConnection,
        live: connectionState === "live",
        active: !result && snapshot.basis.gameId === target.gameId &&
          snapshot.basis.contextId === target.contextId &&
          snapshot.players.some(p => p.seatId === snapshot.viewerSeatId && !p.eliminated),
      })
    : null;
  const readDeveloperCards = useCallback(
    async (query: string, random: boolean, signal?: AbortSignal) => {
      if (!import.meta.env.DEV || !scope || !owner || !services || !target) return null;
      try {
        const reply = await services.api.developerCards(
          await ownerBearer(services, owner),
          target.gameId,
          { contextId: target.contextId, query, random },
          signal,
        );
        return reply.status === "success" ? reply.data.cards : null;
      } catch {
        return null;
      }
    },
    [scope, owner, services, target],
  );
  const devAccess = useQuery(developerAccessOptions(scope,
    async signal => (await readDeveloperCards("", false, signal)) !== null));
  const approved = scope !== null && devAccess.data === true;
  const developerCards = useCallback(
    async (query: string, random: boolean, signal?: AbortSignal) => {
      const cards = await readDeveloperCards(query, random, signal);
      if (signal?.aborted) return null;
      if (cards === null) revokeDeveloperAccess(queryClient, scope);
      return cards;
    },
    [queryClient, scope, readDeveloperCards],
  );

  const sendAction = useCallback(
    async (action: MatchActionCommand, onAccepted?: () => void, mana?: readonly StagedManaTap[]) => {
      if (!owner || !services || !target || !snapshot || commandPending || submitting.current ||
          connectionStateRef.current !== "live") return;
      if (action.kind === "developer" && !approved) return;
      submitting.current = true;
      setSending(true);
      setCommandError(null);
      try {
        const bearer = await ownerBearer(services, owner);
        let current = snapshot;
        // An ACK is not a new hand. Use an inline command-view snapshot immediately
        // (zero grace wait, zero POST /view), or a matching authoritative stream
        // frame as soon as it arrives before falling back to POST /view.
        const refreshTable = async (
          accepted?: PlayerSnapshot["basis"],
          inlineSnapshot?: PlayerSnapshot,
        ) => {
          const result = await syncAcceptedCommandView({
            api: services.api,
            bearer,
            target,
            current,
            accepted,
            inlineSnapshot,
            isLive: () => connectionStateRef.current === "live",
            latestSnapshot: () => latestSnapshot.current,
            receiveSnapshot,
            onAcceptedBasis: (basis, viewerSeatId) =>
              setAcceptedView({ basis, viewerSeatId }),
            setAwaitingView: (handle) => {
              awaitingView.current = handle;
            },
            getAwaitingView: () => awaitingView.current,
            signal: unmountController.current?.signal,
          });
          current = result.snapshot;
          return result.synced;
        };
        let finalAction: MatchActionCommand = action;

        if (mana?.length && action.kind !== "concede") {
          // Passing with floating mana and playing another land require a
          // separate command. Continue only from the exact acknowledged view.
          const follow = action.kind === "pass" || action.kind === "play-land";
          const flushAction: MatchActionCommand =
            follow || requiresCommittedManaBeforeDraft(action)
              ? { kind: "activate-mana", source: mana.at(-1)!.source, ability: mana.at(-1)!.ability }
              : action;
          const planReq: PlayerDecisionProbeRequest = {
            kind: "mana-plan",
            viewerSeatId: current.viewerSeatId,
            basis: current.basis,
            requestId: crypto.randomUUID(),
            stagedTaps: mana.map(({ source, ability }) => ({ source, ability })),
            action: flushAction,
            autoTap,
          };
          const planRes = await services.api.gameDecisionProbe(
            bearer,
            planReq,
            AbortSignal.timeout(15000),
          );
          const plannedActions =
            planRes.status === "success" &&
            validPlayerDecisionProbe(planRes.data, planReq) &&
            planRes.data.kind === "mana-plan" &&
            planRes.data.valid &&
            planRes.data.actions?.length
              ? planRes.data.actions
              : null;
          const commands: import("@spellwake/application-contracts").PlayerCommand[] | null =
            plannedActions
              ? plannedActions.map((act) => ({
                  action: act,
                  basis: current.basis,
                  requestId: crypto.randomUUID(),
                }))
              : null;
          if (!commands) {
            setCommandError("These lands cannot pay for that action.");
            return;
          }
          const stagedStartVisuals = latestMovementFrameRef.current;
          const result = commands.length === 1
            ? await services.api.gameCommand(bearer, target.gameId, commands[0]!)
            : await services.api.gameCastBatch(bearer, target.gameId, commands);
          if (result.status === "success") {
            onAccepted?.();
            const synced = await refreshTable(result.data.basis, result.data.snapshot);
            if (!follow || !synced || !samePlayerBasis(current.basis, result.data.basis) ||
                current.decisions.length || connectionStateRef.current !== "live" ||
                !current.turn?.prioritySeatIds.includes(current.viewerSeatId) ||
                current.turn.step !== snapshot.turn?.step || current.turn.number !== snapshot.turn.number ||
                current.stack.length !== snapshot.stack.length) return;
            if (action.kind === "play-land") {
              const land = currentObject(snapshot, current, action.source, false, {
                before: stagedStartVisuals?.objectVisualIds,
                now: latestMovementFrameRef.current?.objectVisualIds,
              });
              if (!land || !current.landPlayOffers?.includes(land.handle)) return;
              finalAction = { ...action, source: land.handle };
            }
            onAccepted = undefined;
          } else {
            setCommandError("Could not confirm payment. Check the table and mana sources.");
            await refreshTable();
            return;
          }
        }
        const extra = findActionOffer(current.actionOffers, action);
        if (extra?.taps?.length) {
          // These special actions can spend floating mana, but cannot end a cast batch.
          const manual = action.kind === "foretell" || action.kind === "suspend" ||
            action.kind === "plot";
          if (manual || !autoTap || extra.taps.some(t => t.chosenColor)) {
            setCommandError("Choose your mana sources before paying.");
            return;
          }
          const batch: import("@spellwake/application-contracts").PlayerCommand[] = extra.taps.map(({ source, ability }) => ({
            requestId: crypto.randomUUID(), basis: current.basis,
            action: { kind: "activate-mana", source, ability },
          }));
          batch.push({ requestId: crypto.randomUUID(), basis: current.basis, action });
          const result = await services.api.gameCastBatch(bearer, target.gameId, batch);
          if (result.status === "success") {
            onAccepted?.();
            await refreshTable(result.data.basis, result.data.snapshot);
          } else {
            setCommandError("The action changed. Check the table before trying again.");
            await refreshTable();
          }
          return;
        }
        // Accepted taps are real commands. Never replay a tap after a lost response.
        if (
          (action.kind === "cast-untargeted" ||
            action.kind === "cast-targeted" ||
            action.kind === "cast-with-resources" ||
            action.kind === "activate-untargeted-ability" ||
            action.kind === "activate-ability" ||
            action.kind === "activate-permanent-targets" ||
            action.kind === "activate-with-cost-objects" ||
            action.kind === "activate-untargeted-x" ||
            action.kind === "activate-loyalty-x" ||
            action.kind === "cycle" ||
            action.kind === "transmute" ||
            action.kind === "ninjutsu") &&
          (action.payment === null ||
            (action.kind === "cast-with-resources" && action.payment.useGrantedFlashback && !action.payment.fromLots))
        ) {
          const offer = paymentOffer(current, action);
          if (!offer && action.kind === "cast-with-resources" && current.castOffers !== undefined) {
            setCommandError("The casting choices changed. Choose how to cast again.");
            return;
          }
          if (offer && !autoTap && offer.paySources?.length &&
              (action.kind === "cast-untargeted" || action.kind === "cast-targeted" || action.kind === "cast-with-resources") &&
              (!action.payment || (action.kind === "cast-with-resources" && action.payment.useGrantedFlashback && !action.payment.fromLots))) {
            // Announce the spell without consuming the solver's preferred taps.
            // The engine now owns which mana abilities and payments remain legal.
            const cast = action.kind === "cast-with-resources" ? action : {
              kind: "cast-with-resources" as const, source: action.source, resources: [],
              target: action.kind === "cast-targeted" ? action.target : null, payment: null,
            };
            finalAction = { ...cast, intent: { ...("intent" in cast ? cast.intent : {}), openManaWindow: true } };
          } else if (offer) {
            const taps = paymentTaps(current, offer);
            if (!taps || (taps.length && !autoTap)) {
              setCommandError("Choose your mana sources before paying.");
              return;
            }
            const batchCommands = paymentBatch(current, action, offer, taps);
            if (batchCommands) {
              const batchRes = await services.api.gameCastBatch(
                bearer,
                target.gameId,
                batchCommands,
              );
              if (batchRes.status === "success") {
                onAccepted?.();
                await refreshTable(batchRes.data.basis, batchRes.data.snapshot);
                return;
              }
              if (batchRes.status === "fail") {
                setCommandError(
                  friendlyFailMessage(
                    batchRes.data,
                    "Couldn’t take that action.",
                  ),
                );
                await refreshTable(undefined);
                return;
              }
              if (batchRes.status === "error") {
                setCommandError("Spellwake couldn’t confirm that action.");
                await refreshTable(undefined);
                return;
              }
              // Only a server without batch support can fall through here.
            }
            if (taps.length && !canFollowPayment(current, action)) {
              setCommandError("Choose your mana sources before paying.");
              return;
            }
            const startVisuals = latestMovementFrameRef.current;
            for (let step = 0; step < taps.length; step++) {
              const updated = paymentOffer(current, finalAction);
              const remaining = updated && paymentTaps(current, updated);
              if (remaining && !remaining.length) break;
              const tap = remaining?.[0];
              if (!tap) {
                setCommandError("The payment changed. Check the available mana and try again.");
                return;
              }
              if (!current.visibleObjects.some((obj) => obj.handle === tap.source &&
                  obj.abilities.some((ab) => ab.handle === tap.ability && ab.kind === "mana"))) {
                setCommandError("The available mana sources changed. Choose again.");
                return;
              }
              const tapRes = await services.api.gameCommand(
                bearer,
                target.gameId,
                {
                  requestId: crypto.randomUUID(),
                  basis: current.basis,
                  action: {
                    kind: "activate-mana",
                    source: tap.source,
                    ability: tap.ability,
                  },
                },
              );
              const refreshed = await refreshTable(
                tapRes.status === "success" ? tapRes.data.basis : undefined,
                tapRes.status === "success" ? tapRes.data.snapshot : undefined,
              );
              if (tapRes.status === "fail") {
                setCommandError(
                  friendlyFailMessage(
                    tapRes.data,
                    "Couldn’t tap for mana right now.",
                  ),
                );
                return;
              }
              if (tapRes.status === "error" || !refreshed ||
                  !coversBasis(current, tapRes.data.basis)) {
                setCommandError("Spellwake couldn’t confirm the mana tap.");
                return;
              }
              if (current.decisions.length) {
                const prompt = current.decisions[0]!;
                const answer = plannedColor(prompt, tap);
                if (!answer || current.decisions.length !== 1 ||
                    !prompt.respondingSeatIds.includes(current.viewerSeatId)) {
                  setCommandError("Choose a mana color to finish paying.");
                  return;
                }
                const choice = await services.api.gameCommand(bearer, target.gameId, {
                  requestId: crypto.randomUUID(), basis: current.basis, action: answer,
                });
                const updated = await refreshTable(
                  choice.status === "success" ? choice.data.basis : undefined,
                  choice.status === "success" ? choice.data.snapshot : undefined,
                );
                if (choice.status !== "success" || !updated || current.decisions.length ||
                    !coversBasis(current, choice.data.basis)) {
                  setCommandError("Spellwake couldn’t confirm the mana choice.");
                  return;
                }
              }
              const resumed = continuePayment(snapshot, current, action, {
                objectBefore: startVisuals?.objectVisualIds,
                objectNow: latestMovementFrameRef.current?.objectVisualIds,
                stackBefore: startVisuals?.stackVisualIds,
                stackNow: latestMovementFrameRef.current?.stackVisualIds,
              });
              if (!resumed) {
                setCommandError("The available plays changed. Choose again.");
                return;
              }
              finalAction = resumed;
            }
            const confirmed = paymentOffer(current, finalAction);
            if (taps.length && (!confirmed || confirmed.paySources?.length)) {
              setCommandError("The payment changed. Check the available mana and try again.");
              return;
            }
            if (confirmed?.payment && "payment" in finalAction) {
              finalAction = { ...finalAction, payment: confirmed.payment };
            }
          }
        }

        const res = await services.api.gameCommand(bearer, target.gameId, {
          requestId: crypto.randomUUID(),
          basis: current.basis,
          action: finalAction,
        });
        if (finalAction.kind === "developer" && res.status !== "success") {
          revokeDeveloperAccess(queryClient, scope);
        }
        if (res.status === "fail") {
          const isStaleDecision =
            res.data &&
            typeof res.data === "object" &&
            (res.data as Record<string, unknown>)["decision"] === "stale";
          setCommandError(
            isStaleDecision
              ? "That prompt expired — refreshing table…"
              : friendlyFailMessage(res.data, "Couldn’t take that action."),
          );
          if (isStaleDecision) {
            setAcceptedView(null);
            await refreshTable(undefined, undefined);
            return;
          }
        } else if (res.status === "error") {
          setCommandError("Spellwake couldn’t confirm that action.");
        } else {
          onAccepted?.();
          // A concession may end this game before the match handoff completes.
          // Read its result immediately, including when no new turn is issued.
          // In multiplayer the game can continue with the viewer spectating.
          if (finalAction.kind === "concede" && target.matchId) {
            void readResult({ cancelRefetch: false });
          }
        }
        // An unavailable response doesn't tell us whether the command committed.
        // Read back the authoritative state without replaying the action.
        await refreshTable(
          res.status === "success" ? res.data.basis : undefined,
          res.status === "success" ? res.data.snapshot : undefined,
        );
      } catch {
        if (action.kind === "developer") revokeDeveloperAccess(queryClient, scope);
        setCommandError("Couldn’t send action.");
      } finally {
        submitting.current = false;
        setSending(false);
      }
    },
    [owner, services, target, snapshot, commandPending, receiveSnapshot, autoTap, readResult, approved, queryClient, scope],
  );

  const canceled = !target && (
    (roomHandoff.data?.state === "admitted" && roomHandoff.data.game?.state === "canceled") ||
    (latestMatch.data && "canceled" in latestMatch.data)
  );
  // Between games the previous table stays mounted behind the result while
  // sideboarding. The next reservation has its own chooser and query key.
  const reservedGameId = canceled ? undefined : target
    ? standing?.next.kind === "reserved" ? standing.next.gameId : undefined
    : roomHandoff.data?.state === "admitted"
      ? roomHandoff.data.game?.id
      : latestMatch.data && "reserved" in latestMatch.data
        ? latestMatch.data.reserved
        : undefined;
  const activeSessionQuery = useQuery<ActiveSessionResponse | null>({
    queryKey: ["match-active-session", owner?.accountId, sessionMatch, reservedGameId ?? target?.gameId],
    enabled: !canceled && !!owner && !!services && (!!sessionMatch || !!directTarget),
    refetchInterval: ({ state }) => state.status === "error" ? 5000 : reservedGameId ? 1500 : false,
    staleTime: reservedGameId ? 0 : 30_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        AbortSignal.any([signal, AbortSignal.timeout(5000)]),
      );
      if (res.status !== "success") throw new Error("Could not read match session.");
      return res.data;
    },
  });

  const formatName = useMemo(() => {
    if (matchMetaQuery.data?.customFormatName)
      return matchMetaQuery.data.customFormatName;
    const syncTitle = activeSessionQuery.data?.activeSyncEvent?.title?.trim();
    const matchesCurrent =
      !activeSessionQuery.data?.activeMatch?.matchId ||
      activeSessionQuery.data.activeMatch.matchId === target?.matchId;
    if (syncTitle && matchesCurrent) return syncTitle;
    const formatId = matchMetaQuery.data?.formatId;
    if (!formatId) return undefined;
    return (formats.data?.pages ?? [])
      .flatMap((page) => page.items)
      .find((item) => item.id === formatId)?.name;
  }, [
    activeSessionQuery.data?.activeSyncEvent?.title,
    activeSessionQuery.data?.activeMatch?.matchId,
    target?.matchId,
    formats.data?.pages,
    matchMetaQuery.data?.customFormatName,
    matchMetaQuery.data?.formatId,
  ]);

  const serverTurnClocks = useMemo(
    () => parseSeatTurnClocks(seatsQuery.data),
    [seatsQuery.data],
  );
  const isSingleGame = matchMetaQuery.data
    ? matchMetaQuery.data.structure === "bo1"
    : undefined;
  const seatTurnClocks = useMemo(
    () =>
      snapshot
        ? resolveMatchSeatTurnClocks(
            snapshot,
            serverTurnClocks,
            isSingleGame !== false,
          )
        : new Map(),
    [snapshot, serverTurnClocks, isSingleGame],
  );

  if (state.status === "signed_out") return { status: "signed-out" };
  if (state.status === "loading") return { status: "loading" };
  if (state.status !== "ready") return { status: "unavailable" };
  if (state.session.state === "needs_registration")
    return { status: "unregistered" };

  if (canceled) return { status: "canceled", onLeave };

  const sessionMatchData = activeSessionQuery.data?.activeMatch;
  // Direct game/context links can omit the match ID. Only reuse a session
  // that positively identifies this game, never an unrelated active match.
  const resolvedMatchId = sessionMatch ?? (
    directTarget && sessionMatchData?.opening?.gameId === directTarget.gameId
      ? sessionMatchData.matchId
      : null
  );
  const opening = sessionMatchData && sessionMatchData.matchId === resolvedMatchId
    ? sessionMatchData.opening : undefined;
  const reservation = reservedOpening(sessionMatchData, sessionMatch, reservedGameId);
  if (reservation && sessionMatch) {
    const viewer = seatsQuery.data?.find(s => s["accountId"] === state.session.accountId);
    const seatId = viewer?.["seatId"] ?? viewer?.["id"];
    const baseOpening = lineup ? lobbyOpening(reservation, lineup.seats) : reservation;
    return {
      status: "opening",
      structure: matchMetaQuery.data?.structure,
      formatName,
      matchId: sessionMatch,
      seatNames,
      seatBadges,
      viewerSeatId: typeof seatId === "string" ? seatId : reservation.seats.find(seat =>
        !seat.aiTier && !!viewerName && seat.name === viewerName
      )?.seatId,
      opening: {
        ...baseOpening,
        seats: baseOpening.seats.map((seat) => seat.aiTier
          ? { ...seat, name: seatNames.get(seat.seatId) ?? seat.name }
          : seat),
      },
      refresh: () => {
        void activeSessionQuery.refetch();
        if (target) void standingQuery.refetch();
        else if (isUuid(params.roomId)) void roomHandoff.refetch();
        else void latestMatch.refetch();
      },
      onLeave,
    };
  }
  if (started || (reservedGameId && !activeSessionQuery.isError)) return { status: "loading" };
  if (reservedGameId && activeSessionQuery.isError) return { status: "unavailable" };
  if (!target) {
    if (roomHandoff.isLoading || latestMatch.isLoading || activeSessionQuery.isLoading ||
        (latestMatch.data && "reserved" in latestMatch.data) ||
        (roomHandoff.data?.state === "admitted" && !roomHandoff.data.game?.contextId))
      return { status: "loading" };
    if (latestMatch.isError || explicitMatchId) return { status: "unavailable" };
    if (roomHandoff.data?.state === "waiting") return { status: "loading" };
    return { status: "idle" };
  }
  if (((directTarget && !target.matchId) || (lineup?.arriving && !lineup.roll)) && activeSessionQuery.isLoading) return { status: "loading" };
  if (connectionState === "ended" && supersededGame === target.gameId && (!result || !snapshot)) {
    // A direct link can carry unrelated match and game IDs. Never suppress
    // another table's prompt on the strength of a URL parameter alone.
    const confirmedMatch = directTarget
      ? sessionMatchData?.opening?.gameId === target.gameId ? sessionMatchData.matchId : null
      : resolvedMatchId;
    return { status: "superseded", gameId: target.gameId, matchId: confirmedMatch };
  }
  if (connectionState === "ended" && !result) return { status: "unavailable" };
  if (!snapshot) return { status: "loading" };

  return {
    status: "ready",
    matchId: target.matchId ?? resolvedMatchId,
    gameId: target.gameId,
    ...(formatName ? { formatName } : {}),
    ...(isSingleGame !== undefined ? { isSingleGame } : {}),
    snapshot,
    ...(movementFrame ? { movementFrame } : {}),
    ...(opening?.gameId === target.gameId ? {
      opening: {
        ...opening,
        seats: opening.seats.map((seat) => seat.aiTier
          ? { ...seat, name: seatNames.get(seat.seatId) ?? seat.name }
          : seat),
      },
    } : {}),
    seatPets,
    seatAppearances,
    seatNames,
    ...(humanOpponents.length > 0 ? { humanOpponents } : {}),
    ...(seatBadges.size > 0 ? { seatBadges } : {}),
    ...(seatTurnClocks.size > 0 ? { seatTurnClocks } : {}),
    prints,
    ...(customFaceByRevisionId.size > 0 ? { customFaceByRevisionId } : {}),
    ...(castOffers !== undefined ? { castOffers } : {}),
    connectionState,
    reconnect,
    quoteMana,
    probeCombat,
    probeDecision,
    result: target.matchId && !standingQuery.data ? null : result,
    series,
    commandPending: commandPending || connectionState !== "live",
    commandError,
    dismissCommandError: () => setCommandError(null),
    sendAction,
    canPlanMana: true,
    focusTargets,
    loadMorePrices,
    loadingPrices,
    priceOrigin,
    searchChoices,
    ...(approved ? { developerCards, developerScope: scope } : {}),
    lastServerSyncAtMs,
    chat: {
      messages: chatQuery.data ?? [],
      send: target.matchId ? sendChat : null,
    },
    onLeave,
  };
}
