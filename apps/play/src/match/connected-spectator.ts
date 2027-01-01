import { useMemo } from "react";
import {
  newestSpectatorFrame,
  retrySpectatorRead,
  spectatorRefetchIntervalMs,
} from "./spectator-frame";
import { useQuery } from "@tanstack/react-query";
import { matchDetailSchema } from "@spellwake/application-contracts";
import {
  rawMatchSeats,
  useViewerSeats,
  viewerName,
} from "./use-seat-presentation";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { seatRows } from "../league/history-read";
import { gameRows } from "./match-series";
import { visibleFaceUrl } from "./match-prints";
import { useMatchPrints } from "./use-match-prints";
import type { ReplaySource } from "./replay-sources";
import type { SpectatorWindowPolicy } from "./spectator-overlay";

function items(data: Record<string, unknown>): readonly unknown[] {
  return Array.isArray(data["items"]) ? data["items"] : [];
}

/**
 * Connects `/spectate/:matchId` to a live in-progress (or just-started) match
 * via `POST /v1/games/{game}/spectator-view`, polling every 1 second so the
 * Spectator Host watches every turn, card play, life total, and result live.
 */
export function useConnectedSpectator(
  matchId: string,
  serverPolicy: SpectatorWindowPolicy,
): ReplaySource {
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );
  const formats = useDeckFormats();
  const read = !!owner && !!services;

  type SpectatorMatchData = {
    detail: ReturnType<typeof matchDetailSchema.parse>;
    seats: ReturnType<typeof seatRows>;
    rawSeats: Array<Record<string, unknown>>;
    games: ReturnType<typeof gameRows>;
  };

  const match = useQuery<SpectatorMatchData | null>({
    queryKey: ["spectator-match", owner?.accountId, matchId],
    enabled: read,
    refetchInterval: (query) => {
      const games = query.state.data?.games ?? [];
      const hasContext = games.some((g) => g.contextId !== null);
      return hasContext ? 5000 : 1500;
    },
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to spectate.");
      const bearer = await ownerBearer(services, owner);
      const [detail, seats, games] = await Promise.all([
        services.api.matchDetail(bearer, matchId, signal),
        services.api.matchSeats(bearer, matchId, null, 12, signal),
        services.api.matchGames(bearer, matchId, null, 10, signal),
      ]);
      if (
        detail.status === "fail" ||
        seats.status === "fail" ||
        games.status === "fail"
      )
        return null;
      if (
        detail.status !== "success" ||
        seats.status !== "success" ||
        games.status !== "success"
      ) {
        throw new Error("Match unavailable.");
      }
      const seatItems = items(seats.data);
      return {
        detail: matchDetailSchema.parse(detail.data),
        seats: seatRows(seatItems),
        rawSeats: rawMatchSeats(seatItems),
        games: gameRows(items(games.data)),
      };
    },
  });

  const playableGames = useMemo(
    () => (match.data?.games ?? []).filter((g) => g.contextId !== null),
    [match.data?.games],
  );
  // The server enforces the same rule again when projecting each frame.
  const showHands = match.data?.detail.match.competitive === false &&
    serverPolicy.revealHandsAfterDelay;
  const liveView = useQuery<
    Awaited<ReturnType<typeof newestSpectatorFrame>> | "denied"
  >({
    queryKey: [
      "spectator-live-view",
      owner?.accountId,
      matchId,
      serverPolicy,
      showHands,
    ],
    enabled: read && playableGames.length > 0,
    refetchInterval: (query) =>
      spectatorRefetchIntervalMs(
        query.state.status,
        query.state.data,
        serverPolicy,
      ),
    gcTime: 0,
    // A fast turn can invalidate the observation mid-read. Retry once in the same scope.
    retry: retrySpectatorRead,
    retryDelay: 100,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return "denied" as const;
      const bearer = await ownerBearer(services, owner);
      return newestSpectatorFrame(
        playableGames,
        showHands,
        (gameId, context, reveal) =>
          services.api.spectatorGameView(
            bearer,
            gameId,
            context,
            reveal,
            signal,
          ),
      );
    },
  });
  // Retain a previously authorized frame only on transport failure. A server refusal
  // replaces the frame, and changing access or account uses a separate key.
  const frame = typeof liveView.data === "object" ? liveView.data : null;
  const gameIndex = playableGames.findIndex(
    (game) => game.id === frame?.gameId,
  );
  const game = playableGames[gameIndex];
  const snapshot = frame?.snapshot ?? null;

  const prints = useMatchPrints(snapshot?.visibleObjects);

  const presentation = useViewerSeats(
    matchId,
    match.data?.rawSeats,
    match.data?.detail.match.competitive === true,
  );

  const seatNames = useMemo(() => {
    const map = new Map<string, string>();
    for (const seat of match.data?.seats ?? []) {
      map.set(seat.id, viewerName(seat));
    }
    return map;
  }, [match.data?.seats]);

  const activeSessionQuery = useQuery({
    queryKey: ["spectator-active-session", owner?.accountId, matchId],
    enabled: read,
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

  if (state.status === "loading") return { status: "loading" };
  if (!owner || !services) return { status: "missing" };
  if (match.isPending) return { status: "loading" };
  if (!match.data || liveView.data === "denied") return { status: "missing" };
  if (!game || !snapshot) return { status: "loading" };

  const formatName =
    match.data.detail.match.customFormatName ??
    (formats.data?.pages ?? [])
      .flatMap((page) => page.items)
      .find((item) => item.id === match.data?.detail.match.formatId)?.name ??
    "";

  const tableTitle =
    activeSessionQuery.data?.activeSyncEvent?.title?.trim() || formatName;

  return {
    status: "ready",
    title: tableTitle,
    isSingleGame: match.data.detail.match.structure === "bo1",
    games: playableGames.map((entry, index) => ({
      id: entry.id,
      label: `Game ${index + 1}`,
    })),
    gameIndex,
    chooseGame: () => undefined,
    seatNames,
    ...presentation,
    formatName,
    prints,
    faceOf: (object) => visibleFaceUrl(prints, object),
    snapshot,
    step: 0,
    steps: 1,
    go: () => undefined,
    nextTurn: () => undefined,
    previousTurn: () => undefined,
    everyHand: null,
    disclosureKey: `spectator:${showHands ? "hands" : "public"}`,
    setEveryHand: () => undefined,
    notice:
      match.isError || liveView.isError
        ? "Couldn’t refresh live spectator view."
        : null,
  };
}
