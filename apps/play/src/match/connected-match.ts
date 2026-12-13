import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTableLineup } from "./table-lineup";
import { formatBotName, isGenericBotName } from "../lib/bot-names";
import type { ActiveSessionResponse } from "@spellwake/application-contracts";
import { useQuery } from "@tanstack/react-query";
import { useAtomValue } from "jotai";
import {
  cardArtProfileSchema,
  identifierSchema,
  matchDetailSchema,
  type AppearanceSelection,
  type CustomCardRevisionView,
  type PlayerBasis,
  type PlayerCommand,
  type PlayerCursor,
  type PlayerSnapshot,
  type RoomGameHandoff,
} from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  resolvePortraitSealId,
  type RankBadgeInput,
} from "@spellwake/rank-emblem/spec";
import { botPortraitForTier } from "../routes/events/TableAvatar";
import type { Portrait } from "../account/account-sources";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { friendlyFailMessage } from "../lib/friendly-errors";
import {
  acquireCustomArtUrl,
  releaseCustomArtUrl,
} from "../data/custom-art-cache";
import { scryfallImage } from "../data/scryfall-images";
import {
  BAKED_CARD_WIDTH,
  buildCustomCardFrameInput,
  computePrintingVisualSignature,
  getOrBakeCustomCardFaceUrl,
  isFlippableTwoFaceLayout,
  makeBakedCardKey,
  readBakedCustomCardUrl,
  readStoredPrintingAndSet,
} from "../routes/custom-cards/custom-sets-store";
import type { StudioDraftFace } from "../custom-cards/studio-draft";
import type { CastOffer } from "./cast-draft";
import {
  gameResult,
  gameRow,
  looksFinished,
  type GameRow,
} from "./game-result";
import { useConnectedSideboard } from "./connected-sideboard";
import { useMatchPrints } from "./use-match-prints";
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

type ActiveGameTarget = {
  matchId: string | null;
  gameId: string;
  contextId: string;
};

type MatchLookup = ActiveGameTarget | { matchId: string; reserved: true } | null;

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
      if (data?.state === "admitted" && data.game?.contextId) return false;
      return 1500;
    },
    queryFn: async ({ signal }): Promise<RoomGameHandoff | null> => {
      if (!owner || !services || !isUuid(params.roomId)) return null;
      const res = await services.api.roomGame(
        await ownerBearer(services, owner),
        params.roomId,
        signal,
      );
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
    refetchInterval: ({ state }) =>
      state.data && "reserved" in state.data ? 1600 : false,
    queryFn: async ({ signal }): Promise<MatchLookup> => {
      if (!owner || !services) return null;
      const bearer = await ownerBearer(services, owner);
      let matchId = explicitMatchId;
      if (!matchId) {
        const listRes = await services.api.matches(bearer, null, 20, signal);
        if (listRes.status !== "success") return null;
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
      if (gamesRes.status !== "success") return null;
      const games = Array.isArray(gamesRes.data["items"])
        ? (gamesRes.data["items"] as Array<Record<string, unknown>>)
        : [];
      // No playable context exists while the winner is choosing a starter.
      if (
        games.some((row) => row["state"] === "reserved") &&
        !games.some((row) => row["state"] === "active")
      ) return { matchId, reserved: true };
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
  const seatPets = useMemo(() => {
    const pets = new Map<string, string>();
    for (const [seatId, appearance] of seatAppearances) {
      if (appearance.petId) pets.set(seatId, appearance.petId);
    }
    return pets;
  }, [seatAppearances]);
  const [snapshot, setSnapshot] = useState<PlayerSnapshot | null>(null);
  const [lastServerSyncAtMs, setLastServerSyncAtMs] = useState(Date.now);
  const [connectionState, setConnectionState] =
    useState<MatchConnectionState>("connecting");
  const connectionStateRef = useRef<MatchConnectionState>("connecting");
  const updateConnectionState = useCallback((next: MatchConnectionState) => {
    connectionStateRef.current = next;
    setConnectionState(next);
  }, []);
  const latestBasisRef = useRef<PlayerBasis | null>(null);
  const pendingStreamWaitRef = useRef<{
    basis: PlayerBasis;
    resolve: (covered: boolean) => void;
  } | null>(null);
  const basisCovers = useCallback(
    (candidate: PlayerBasis | null, required: PlayerBasis): boolean =>
      candidate !== null &&
      candidate.gameId === required.gameId &&
      candidate.contextId === required.contextId &&
      (BigInt(candidate.epoch) > BigInt(required.epoch) ||
        (candidate.epoch === required.epoch &&
          BigInt(candidate.revision) >= BigInt(required.revision))),
    [],
  );
  const applySnapshot = useCallback(
    (next: PlayerSnapshot) => {
      const current = latestBasisRef.current;
      if (
        current &&
        current.gameId === next.basis.gameId &&
        current.contextId === next.basis.contextId &&
        basisCovers(current, next.basis) &&
        !(
          current.epoch === next.basis.epoch &&
          current.revision === next.basis.revision
        )
      ) {
        return;
      }
      latestBasisRef.current = next.basis;
      setSnapshot(next);
      const wait = pendingStreamWaitRef.current;
      if (wait && basisCovers(next.basis, wait.basis)) {
        pendingStreamWaitRef.current = null;
        wait.resolve(true);
      }
    },
    [basisCovers],
  );
  const [commandPending, setCommandPending] = useState(false);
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
      const unread = { standing: null, settled: false };
      if (!owner || !services || !target?.matchId) return unread;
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
      if (!detail?.success || gamesRes.status !== "success") return unread;
      if (detail.data.match.structure === "bo1")
        return { standing: null, settled: true };
      const items = (data: Record<string, unknown>) =>
        Array.isArray(data["items"]) ? (data["items"] as unknown[]) : [];
      const standing = seriesStanding(
        detail.data,
        gameRows(items(gamesRes.data)),
        decisionsRes.status === "success"
          ? ownDecisions(items(decisionsRes.data))
          : [],
        target.gameId,
        seatCount,
      );
      return { standing, settled: standing?.next.kind === "over" };
    },
  });
  const standing = standingQuery.data?.standing ?? null;

  // The next game has been dealt: this page follows the match to it.
  const started = standing?.next.kind === "started" ? standing.next : null;
  const matchId = target?.matchId ?? null;
  useEffect(() => {
    if (!started || !matchId) return;
    cursorRef.current = null;
    latestBasisRef.current = null;
    pendingStreamWaitRef.current?.resolve(false);
    pendingStreamWaitRef.current = null;
    setSnapshot(null);
    setSeatAppearances(new Map());
    updateConnectionState("connecting");
    setFollowed({
      matchId,
      gameId: started.gameId,
      contextId: started.contextId,
    });
  }, [started, matchId, updateConnectionState]);

  // Starting the next game at once means answering with the deck already
  // being played. The room this match came from is where that deck is named.
  const deciding = standing?.next.kind === "deciding" ? standing.next : null;
  const playedDeck = useQuery({
    queryKey: ["match-played-deck", owner?.accountId, params.roomId],
    enabled: !!deciding && !!owner && !!services && isUuid(params.roomId),
    staleTime: Infinity,
    queryFn: async ({ signal }): Promise<string | null> => {
      if (!owner || !services || !isUuid(params.roomId)) return null;
      const res = await services.api.roomEnrichedDetail(
        await ownerBearer(services, owner),
        params.roomId,
        signal,
      );
      if (res.status !== "success") return null;
      return (
        res.data.slots.find((slot) => slot.accountId === owner.accountId)
          ?.deckRevisionId ?? null
      );
    },
  });
  const [answer, setAnswer] = useState<{
    decisionId: string;
    state: "pending" | "failed";
  } | null>(null);
  // The list the next game keeps: the one chosen after an earlier game, or
  // the one the match began with.
  const deckRevisionId =
    deciding?.lastChosenRevisionId ?? playedDeck.data ?? null;
  const refetchStanding = standingQuery.refetch;
  const answerWith = useCallback(
    async (selectedRevisionId: string): Promise<boolean> => {
      if (!owner || !services || !deciding) return false;
      setAnswer({ decisionId: deciding.decisionId, state: "pending" });
      let taken = false;
      try {
        const res = await services.api.betweenGameReply(
          await ownerBearer(services, owner),
          {
            requestId: crypto.randomUUID(),
            decisionId: deciding.decisionId,
            expectedRevision: deciding.matchRevision,
            selectedRevisionId,
          },
        );
        taken = res.status === "success";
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
  const ready = useCallback(async () => {
    if (deckRevisionId) await answerWith(deckRevisionId);
  }, [answerWith, deckRevisionId]);
  const sideboard = useConnectedSideboard({
    matchId: target?.matchId ?? null,
    revisionId: deckRevisionId,
    deciding: !!deciding,
    over: standing?.next.kind === "over",
    answer: answerWith,
  });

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
    // A finished game has nothing more to send.
    if (!owner || !services || !target || finished) return;
    const abort = new AbortController();
    let stopped = false;
    updateConnectionState("connecting");

    const confirmActivity = () => {
      if (stopped || abort.signal.aborted) return;
      setLastServerSyncAtMs(Date.now());
      updateConnectionState("live");
    };

    const runLoop = async () => {
      let attempt = 0;
      while (!stopped && !abort.signal.aborted) {
        try {
          const bearer = await ownerBearer(services, owner);
          if (!cursorRef.current) {
            const view = await services.api.gameView(
              bearer,
              target.gameId,
              target.contextId,
              abort.signal,
            );
            if (stopped || abort.signal.aborted) return;
            if (view.status === "success") {
              applySnapshot(view.data);
              confirmActivity();
              attempt = 0;
            }
          } else {
            const rec = await services.api.gameReconnect(
              bearer,
              {
                receipts: {
                  gameId: target.gameId,
                  contextId: target.contextId,
                  outstanding: [],
                },
                cursor: cursorRef.current,
              },
              abort.signal,
            );
            if (stopped || abort.signal.aborted) return;
            if (rec.status === "success") {
              confirmActivity();
              if ("snapshot" in rec.data && rec.data.snapshot) {
                applySnapshot(rec.data.snapshot);
              }
              if ("cursor" in rec.data && rec.data.cursor) {
                cursorRef.current = rec.data.cursor;
              }
            }
          }

          const streamRes = await services.api.gameStream(
            bearer,
            target.gameId,
            target.contextId,
            cursorRef.current,
            (frame) => {
              if (stopped || abort.signal.aborted) return;
              confirmActivity();
              if (frame.kind === "snapshot") {
                setSeatAppearances(new Map(
                  frame.presentation.seats.map(({ seatId, appearance }) => [seatId, appearance]),
                ));
                applySnapshot(frame.snapshot);
                cursorRef.current = frame.cursor;
              } else if (frame.kind === "gap") {
                cursorRef.current = frame.cursor;
              }
            },
            abort.signal,
            confirmActivity,
          );
          if (stopped || abort.signal.aborted) return;
          if (streamRes.status === "fail") {
            updateConnectionState("ended");
            return;
          }
        } catch {
          if (stopped || abort.signal.aborted) return;
        }
        attempt += 1;
        updateConnectionState("reconnecting");
        await new Promise((resolve) =>
          window.setTimeout(resolve, Math.min(5000, 800 * attempt)),
        );
      }
    };

    void runLoop();
    return () => {
      stopped = true;
      abort.abort();
      pendingStreamWaitRef.current?.resolve(false);
      pendingStreamWaitRef.current = null;
    };
  }, [owner, services, target, finished, applySnapshot, updateConnectionState]);

  const formats = useDeckFormats();

  // Read match metadata once to determine competitive vs casual badge policy.
  const matchMetaQuery = useQuery({
    queryKey: ["match-meta", owner?.accountId, target?.matchId],
    enabled: !!owner && !!services && !!target?.matchId,
    staleTime: Infinity,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !target?.matchId) return null;
      const res = await services.api.matchDetail(
        await ownerBearer(services, owner),
        target.matchId,
        signal,
      );
      if (res.status !== "success") return null;
      const parsed = matchDetailSchema.safeParse(res.data);
      return parsed.success ? parsed.data.match : null;
    },
  });

  // Resolve seat usernames, portraits, and portrait seals from match seats.
  const seatsQuery = useQuery({
    queryKey: ["match-seats", owner?.accountId, target?.matchId],
    enabled: !!owner && !!services && !!target?.matchId,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !target?.matchId) return [];
      const res = await services.api.matchSeats(
        await ownerBearer(services, owner),
        target.matchId,
        null,
        12,
        signal,
      );
      if (res.status !== "success") return [];
      return Array.isArray(res.data["items"])
        ? (res.data["items"] as Array<Record<string, unknown>>)
        : [];
    },
  });

  const seatPortraitIds = useMemo(() => {
    const ids = new Set<string>();
    for (const raw of seatsQuery.data ?? []) {
      const parsed = cardArtProfileSchema.safeParse(raw["cardArtProfile"]);
      if (parsed.success) ids.add(parsed.data.printingId);
    }
    return [...ids].sort();
  }, [seatsQuery.data]);

  const seatPortraitUrls = useQuery({
    queryKey: ["match-seat-art", owner?.accountId, seatPortraitIds.join(",")],
    enabled: !!owner && !!services && seatPortraitIds.length > 0,
    staleTime: 10 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return new Map<string, string>();
      const res = await services.api.cardMetadata(
        await ownerBearer(services, owner),
        { printingIds: seatPortraitIds },
        signal,
      );
      const map = new Map<string, string>();
      if (res.status === "success") {
        for (const p of res.data.printings) {
          const url = scryfallImage(p.externalPrintingRef, "art_crop") ?? p.imageUrl;
          if (url) map.set(p.printingId, url);
        }
      }
      return map;
    },
  });

  const lineup = useTableLineup(target?.matchId ?? null);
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
  const seatBadges = useMemo(() => {
    const map = new Map<string, { portrait: Portrait | null; sealId: ReturnType<typeof resolvePortraitSealId> }>();
    const isCompetitive = matchMetaQuery.data?.competitive === true;
    const parseRank = (val: unknown): RankBadgeInput | null => {
      if (!val || typeof val !== "object") return null;
      const obj = val as Record<string, unknown>;
      if (typeof obj["tier"] !== "string") return null;
      return {
        tier: obj["tier"],
        division: typeof obj["division"] === "number" ? obj["division"] : null,
        rating:
          typeof obj["rating"] === "string" || typeof obj["rating"] === "number"
            ? obj["rating"]
            : null,
      };
    };
    for (const raw of seatsQuery.data ?? []) {
      const seatId =
        typeof raw["seatId"] === "string"
          ? raw["seatId"]
          : typeof raw["id"] === "string"
            ? raw["id"]
            : null;
      if (!seatId) continue;
      if (raw["controllerKind"] === "ai" || raw["isAi"] === true) {
        const tier = bots.get(seatId)?.tier;
        map.set(seatId, {
          portrait: botPortraitForTier(tier),
          sealId: DEFAULT_UNBADGED_SEAL_ID,
        });
        continue;
      }
      if (raw["controllerKind"] !== "human") continue;
      const art = cardArtProfileSchema.safeParse(raw["cardArtProfile"]);
      const artUrl = art.success
        ? (seatPortraitUrls.data?.get(art.data.printingId) ?? null)
        : null;
      const portrait: Portrait | null =
        art.success && artUrl
          ? {
              artUrl,
              crop: {
                x: art.data.cropX,
                y: art.data.cropY,
                scale: art.data.scale,
              },
            }
          : null;
      const sealId = resolvePortraitSealId({
        context: isCompetitive ? "competitive" : "casual",
        selectedBadge:
          typeof raw["selectedBadge"] === "string" ? raw["selectedBadge"] : null,
        activePatreonTier:
          typeof raw["supporterTier"] === "string"
            ? raw["supporterTier"]
            : raw["supporter"] === true
              ? "initiate"
              : null,
        highestRank: parseRank(raw["highestRank"]),
        formatRank: parseRank(raw["formatRank"]),
      });
      map.set(seatId, { portrait, sealId });
    }
    return map;
  }, [bots, seatsQuery.data, seatPortraitUrls.data, matchMetaQuery.data?.competitive]);

  const seatNames = useMemo(() => {
    const map = new Map<string, string>();
    const players = snapshot?.players ?? [];
    for (const p of players) {
      if (p.seatId === snapshot?.viewerSeatId) {
        map.set(p.seatId, viewerName ?? "You");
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
  }, [snapshot?.players, snapshot?.viewerSeatId, seatsQuery.data, viewerName, bots]);

  // Resolve the scan and treatment together for every visible printing.
  const prints = useMatchPrints(snapshot?.visibleObjects);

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
          const backFace = rev.faces[1] ?? null;
          const hasFlippableBack = Boolean(
            backFace && isFlippableTwoFaceLayout(rev.layout),
          );
          const { printing: storedPrinting, customSet: storedSet } =
            readStoredPrintingAndSet(rev.customCardId);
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
      if (res.status !== "success") return [];
      const rawItems = Array.isArray(res.data["items"])
        ? (res.data["items"] as Array<Record<string, unknown>>)
        : [];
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

  const sendChat = useCallback(
    async (body: string): Promise<boolean> => {
      if (!owner || !services || !target?.matchId) return false;
      const trimmed = body.trim();
      if (!trimmed) return false;
      try {
        const res = await services.api.sendMatchChat(
          await ownerBearer(services, owner),
          target.matchId,
          { requestId: crypto.randomUUID(), body: trimmed },
        );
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
  const castOffers = useMemo((): readonly CastOffer[] | undefined => {
    if (!snapshot || snapshot.castOffers === undefined) return undefined;
    return snapshot.castOffers.map((offer) => ({
      source: offer.source,
      targets: offer.targets ?? null,
      cost: offer.cost,
      payment: autoTap ? "automatic" : "paused",
      paySources: offer.paySources ?? [],
    }));
  }, [snapshot, autoTap]);

  const developerCards = useCallback(
    async (query: string, random: boolean, signal?: AbortSignal) => {
      if (!import.meta.env.DEV || !owner || !services || !target) return null;
      const reply = await services.api.developerCards(
        await ownerBearer(services, owner),
        target.gameId,
        { contextId: target.contextId, query, random },
        signal,
      );
      return reply.status === "success" ? reply.data.cards : null;
    },
    [owner, services, target],
  );

  const sendAction = useCallback(
    async (action: MatchActionCommand, onAccepted?: () => void) => {
      if (!owner || !services || !target || !snapshot || commandPending) return;
      setCommandPending(true);
      setCommandError(null);
      try {
        const bearer = await ownerBearer(services, owner);
        let current = snapshot;
        let finalAction: MatchActionCommand = action;

        const settleAccepted = async (
          accepted: PlayerBasis,
          inlineSnapshot: PlayerSnapshot | undefined,
        ) => {
          onAccepted?.();
          if (inlineSnapshot) {
            applySnapshot(inlineSnapshot);
            return;
          }
          // When the live SSE stream is active, give it a brief grace window to
          // deliver the accepted revision before issuing a duplicate POST /view.
          let covered = basisCovers(latestBasisRef.current, accepted);
          if (!covered && connectionStateRef.current === "live") {
            covered = await new Promise<boolean>((resolve) => {
              const finish = (hit: boolean) => {
                window.clearTimeout(timer);
                resolve(hit);
              };
              const timer = window.setTimeout(() => {
                if (pendingStreamWaitRef.current?.resolve === finish) {
                  pendingStreamWaitRef.current = null;
                }
                resolve(false);
              }, 220);
              pendingStreamWaitRef.current = { basis: accepted, resolve: finish };
            });
          }
          if (!covered && !basisCovers(latestBasisRef.current, accepted)) {
            const fresh = await services.api.gameView(
              bearer,
              target.gameId,
              target.contextId,
            );
            if (fresh.status === "success") applySnapshot(fresh.data);
          }
        };

        // When casting a server-offered spell with payment: null, prefer the
        // single-roundtrip atomic /cast-batch endpoint (zero mana tapped on reject),
        // falling back seamlessly to sequential taps on older servers or exotic casts.
        if (
          (action.kind === "cast-untargeted" ||
            action.kind === "cast-targeted" ||
            action.kind === "cast-with-resources") &&
          action.payment === null
        ) {
          const offer = current.castOffers?.find(
            (entry) => entry.source === action.source,
          );
          if (offer) {
            const paySources = offer.paySources ?? [];
            const canUseCastBatch =
              (action.kind === "cast-untargeted" ||
                action.kind === "cast-targeted") &&
              paySources.length > 0 &&
              Boolean(offer.payment);
            if (canUseCastBatch) {
              const tapCommands: PlayerCommand[] = [];
              let allAbilitiesFound = true;
              for (const paySource of paySources) {
                const permanent = current.visibleObjects.find(
                  (obj) => obj.handle === paySource,
                );
                const manaAbility = permanent?.abilities.find(
                  (ab) => ab.kind === "mana",
                );
                if (!permanent || !manaAbility) {
                  allAbilitiesFound = false;
                  break;
                }
                tapCommands.push({
                  requestId: crypto.randomUUID(),
                  basis: current.basis,
                  action: {
                    kind: "activate-mana",
                    source: paySource,
                    ability: manaAbility.handle,
                  },
                });
              }
              if (allAbilitiesFound) {
                const batchCastAction: MatchActionCommand = offer.payment
                  ? { ...action, payment: offer.payment }
                  : action;
                const batchCommands: PlayerCommand[] = [
                  ...tapCommands,
                  {
                    requestId: crypto.randomUUID(),
                    basis: current.basis,
                    action: batchCastAction,
                  },
                ];
                const batchRes = await services.api.gameCastBatch(
                  bearer,
                  target.gameId,
                  batchCommands,
                );
                if (batchRes.status === "success") {
                  await settleAccepted(
                    batchRes.data.basis,
                    batchRes.data.snapshot,
                  );
                  return;
                }
                if (batchRes.status === "fail") {
                  setCommandError(
                    friendlyFailMessage(
                      batchRes.data,
                      "Couldn’t cast that spell right now.",
                    ),
                  );
                  const fresh = await services.api.gameView(
                    bearer,
                    target.gameId,
                    target.contextId,
                  );
                  if (fresh.status === "success") applySnapshot(fresh.data);
                  return;
                }
                if (batchRes.status === "error") {
                  setCommandError(
                    "Couldn’t connect. Check your connection and try again.",
                  );
                  return;
                }
                // batchRes.status === "unsupported": fall through to sequential path.
              }
            }

            for (const paySource of paySources) {
              const permanent = current.visibleObjects.find(
                (obj) => obj.handle === paySource,
              );
              const manaAbility = permanent?.abilities.find(
                (ab) => ab.kind === "mana",
              );
              if (!permanent || !manaAbility) continue;
              const tapRes = await services.api.gameCommand(
                bearer,
                target.gameId,
                {
                  requestId: crypto.randomUUID(),
                  basis: current.basis,
                  action: {
                    kind: "activate-mana",
                    source: paySource,
                    ability: manaAbility.handle,
                  },
                },
              );
              if (tapRes.status === "success" && tapRes.data.snapshot) {
                current = tapRes.data.snapshot;
                applySnapshot(tapRes.data.snapshot);
              } else {
                const refreshed = await services.api.gameView(
                  bearer,
                  target.gameId,
                  target.contextId,
                );
                if (refreshed.status === "success") {
                  current = refreshed.data;
                  applySnapshot(refreshed.data);
                }
              }
              if (tapRes.status === "fail") {
                setCommandError(
                  friendlyFailMessage(
                    tapRes.data,
                    "Couldn’t tap for mana right now.",
                  ),
                );
                return;
              }
              if (tapRes.status === "error") {
                setCommandError("Couldn’t connect. Check your connection and try again.");
                return;
              }
            }
            if (offer.payment) {
              finalAction = { ...action, payment: offer.payment };
            }
          }
        }

        const res = await services.api.gameCommand(bearer, target.gameId, {
          requestId: crypto.randomUUID(),
          basis: current.basis,
          action: finalAction,
        });
        if (res.status === "fail") {
          setCommandError(
            friendlyFailMessage(res.data, "Couldn’t take that action."),
          );
          // Refresh view in case basis moved.
          const fresh = await services.api.gameView(
            bearer,
            target.gameId,
            target.contextId,
          );
          if (fresh.status === "success") applySnapshot(fresh.data);
        } else if (res.status === "error") {
          setCommandError("Couldn’t connect. Check your connection and try again.");
        } else {
          await settleAccepted(res.data.basis, res.data.snapshot);
        }
      } catch {
        setCommandError("Couldn’t send action.");
      } finally {
        setCommandPending(false);
      }
    },
    [owner, services, target, snapshot, commandPending, applySnapshot, basisCovers],
  );

  const sessionMatch = target
    ? target.matchId
    : latestMatch.data?.matchId ?? explicitMatchId ??
      (roomHandoff.data?.state === "admitted" ? roomHandoff.data.matchId : null);
  const activeSessionQuery = useQuery<ActiveSessionResponse | null>({
    queryKey: ["match-active-session", owner?.accountId, sessionMatch, target?.gameId],
    enabled: !!owner && !!services && (!!sessionMatch || !!directTarget),
    refetchInterval: (query) => !target &&
      query.state.data?.activeMatch?.matchId === sessionMatch &&
      query.state.data?.activeMatch?.state === "ready" ? 1500 : false,
    staleTime: 30_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });

  const formatName = useMemo(() => {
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
    matchMetaQuery.data?.formatId,
  ]);

  if (state.status === "signed_out") return { status: "signed-out" };
  if (state.status === "loading") return { status: "loading" };
  if (state.status !== "ready") return { status: "unavailable" };
  if (state.session.state === "needs_registration")
    return { status: "unregistered" };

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
  if (!target) {
    if (opening && sessionMatchData?.state === "ready" && sessionMatchData.eventId) {
      return { status: "opening", eventId: sessionMatchData.eventId };
    }
    if (roomHandoff.isLoading || latestMatch.isLoading || activeSessionQuery.isLoading ||
        (latestMatch.data && "reserved" in latestMatch.data) ||
        (roomHandoff.data?.state === "admitted" && !roomHandoff.data.game?.contextId))
      return { status: "loading" };
    if (latestMatch.isError || explicitMatchId) return { status: "unavailable" };
    return { status: "idle" };
  }
  if (directTarget && !target.matchId && activeSessionQuery.isLoading) return { status: "loading" };
  if (!snapshot) return { status: connectionState === "ended" ? "unavailable" : "loading" };

  const isSingleGame = matchMetaQuery.data
    ? matchMetaQuery.data.structure === "bo1"
    : undefined;

  return {
    status: "ready",
    matchId: target.matchId ?? resolvedMatchId,
    gameId: target.gameId,
    ...(formatName ? { formatName } : {}),
    ...(isSingleGame !== undefined ? { isSingleGame } : {}),
    snapshot,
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
    ...(seatBadges.size > 0 ? { seatBadges } : {}),
    prints,
    ...(customFaceByRevisionId.size > 0 ? { customFaceByRevisionId } : {}),
    ...(castOffers !== undefined ? { castOffers } : {}),
    connectionState,
    result,
    series,
    commandPending,
    commandError,
    dismissCommandError: () => setCommandError(null),
    sendAction,
    ...(import.meta.env.DEV ? { developerCards } : {}),
    lastServerSyncAtMs,
    // Play/draw belongs to the reserved game before a playable context exists.
    // A live snapshot with no turn represents pre-turn decisions (e.g. mulligan).
    chooseOpening: null,
    chat: {
      messages: chatQuery.data ?? [],
      send: target.matchId ? sendChat : null,
    },
    onLeave,
  };
}
