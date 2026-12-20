import { useMemo, useState } from "react";
import { rawMatchSeats, useViewerSeats, viewerName } from "./use-seat-presentation";
import { useQuery } from "@tanstack/react-query";
import {
  matchDetailSchema,
  type PlayerSnapshot,
  type PlayerVisibleEvent,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { useInventoryGap } from "../collection/connected-inventory";
import { ownerBearer } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { seatRows } from "../league/history-read";
import { opponentsLine } from "../league/history-sources";
import { visiblePrint } from "./match-prints";
import { useMatchPrints } from "./use-match-prints";
import { gameRows } from "./match-series";
import {
  historyQuery,
  nextTurn,
  previousTurn,
  replayRequest,
  timeline,
} from "./replay";
import type { ReplaySource } from "./replay-sources";

/** The most history pages read for one game: ten thousand events. */
const MOST_PAGES = 100;
const items = (data: Record<string, unknown>): unknown[] =>
  Array.isArray(data["items"]) ? data["items"] : [];

/**
 * A finished match of the account's, replayed. The match names its games
 * and seats; a game's history lists its events, read from the start; and
 * each step's table is read as it is reached, from the player's own seat or,
 * for a completed match, with hands and libraries shown by default.
 */
export function useConnectedReplay(
  matchId: string,
  gameIndex: number,
  chooseGame: (index: number) => void,
): ReplaySource {
  const gap = useInventoryGap();
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );
  const formats = useDeckFormats();
  const read = !!owner && !!services;

  const match = useQuery({
    queryKey: ["replay-match", owner?.accountId, matchId],
    enabled: read,
    staleTime: Infinity,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to replay.");
      const bearer = await ownerBearer(services, owner);
      const [detail, seats, games] = await Promise.all([
        services.api.matchDetail(bearer, matchId, signal),
        services.api.matchSeats(bearer, matchId, null, 12, signal),
        services.api.matchGames(bearer, matchId, null, 10, signal),
      ]);
      if (
        detail.status !== "success" ||
        seats.status !== "success" ||
        games.status !== "success"
      )
        throw new Error("Match unavailable.");
      return {
        detail: matchDetailSchema.parse(detail.data),
        rawSeats: rawMatchSeats(items(seats.data)),
        seats: seatRows(items(seats.data)),
        // Only a finished game with a table can be replayed.
        games: gameRows(items(games.data)).filter(
          (game) =>
            game.contextId !== null &&
            (game.state === "completed" || game.state === "no_contest"),
        ),
      };
    },
  });
  const presentation = useViewerSeats(matchId, match.data?.rawSeats, match.data?.detail.match.competitive === true);
  const index = Math.max(0, Math.min(gameIndex, (match.data?.games.length ?? 1) - 1));
  const game = match.data?.games[index] ?? null;
  const ownSeat = match.data?.detail.ownSeatId ?? null;

  const history = useQuery({
    queryKey: ["replay-history", owner?.accountId, game?.id],
    enabled: read && !!game?.contextId,
    staleTime: Infinity,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !game?.contextId) return [];
      const bearer = await ownerBearer(services, owner);
      const events: PlayerVisibleEvent[] = [];
      let cursor = null;
      for (let page = 0; page < MOST_PAGES; page += 1) {
        const query = historyQuery({
          gameId: game.id,
          contextId: game.contextId,
          cursor,
        });
        if (!query) break;
        const result = await services.api.gameHistory(bearer, query, signal);
        if (result.status !== "success")
          throw new Error("History unavailable.");
        events.push(...result.data.events);
        if (!result.data.hasMore) break;
        cursor = result.data.scannedThrough;
      }
      return events;
    },
  });
  const line = useMemo(() => timeline(history.data ?? []), [history.data]);

  const [step, setStep] = useState(0);
  const completed = match.data?.detail.match.state === "completed" &&
    game?.state === "completed";
  const [everyHand, setEveryHand] = useState(true);
  const [everyHandOffered, setEveryHandOffered] = useState(true);
  // Reset before rendering a cached game, including when navigating via browser history.
  const [currentGame, setCurrentGame] = useState(game?.id);
  if (game?.id !== currentGame) {
    setCurrentGame(game?.id);
    setStep(0);
    setEveryHand(true);
    setEveryHandOffered(true);
  }
  const canReveal = completed && everyHandOffered;
  const full = canReveal && everyHand;
  const sequence = line.steps[step] ?? null;

  const frame = useQuery<PlayerSnapshot | null>({
    queryKey: [
      "replay-frame",
      owner?.accountId,
      game?.id,
      sequence,
      full,
    ],
    enabled: read && !!game?.contextId && !!ownSeat && sequence !== null,
    staleTime: Infinity,
    retry: false,
    // The table stays on screen while the next step is read.
    placeholderData: (previous, query) => {
      const key = query?.queryKey;
      // Keep the last frame within one game. Never carry a revealed hand into a hidden view.
      return key && key[1] === owner?.accountId && key[2] === game?.id &&
        (key[4] === false || full) && sequence !== null ? previous : undefined;
    },
    queryFn: async ({ signal }) => {
      if (!owner || !services || !game?.contextId || !ownSeat || !sequence)
        return null;
      const request = replayRequest({
        gameId: game.id,
        contextId: game.contextId,
        atEventSequence: sequence,
        perspectiveSeatId: ownSeat,
        everyHand: full,
      });
      if (!request) return null;
      const result = await services.api.gameReplay(
        await ownerBearer(services, owner),
        request,
        signal,
      );
      if (result.status === "success") return result.data.snapshot;
      // The participant view has a separate request, visibility check and cache.
      // A transient full-view error must not strand a player before the first frame.
      if (full && !signal.aborted) {
        if (result.status === "fail" && "mode" in result.data)
          setEveryHandOffered(false);
        else if (result.status === "error")
          setEveryHand(false);
      }
      throw new Error("Step unavailable.");
    },
  });

  const prints = useMatchPrints(frame.data?.visibleObjects);

  const seatNames = useMemo(
    () =>
      new Map(
        (match.data?.seats ?? []).map((seat) => [
          seat.id,
          seat.id === ownSeat ? "You" : viewerName(seat),
        ]),
      ),
    [match.data, ownSeat],
  );

  if (gap) return { status: gap };
  if (match.isPending) return { status: "loading" };
  if (!match.data) return { status: "unavailable" };
  if (!ownSeat || match.data.games.length === 0) return { status: "missing" };
  const format =
    (formats.data?.pages ?? [])
      .flatMap((page) => page.items)
      .find((item) => item.id === match.data.detail.match.formatId)?.name ??
    null;
  const others = match.data.seats
    .filter((seat) => seat.id !== ownSeat)
    .map(viewerName)
    .filter((name) => name.length > 0);
  const last = Math.max(0, line.steps.length - 1);
  const opponentsLabel = opponentsLine(others);
  return {
    status: "ready",
    title: [
      ...(opponentsLabel ? [`vs ${opponentsLabel}`] : []),
      ...(format ? [format] : []),
    ].join(" · "),
    games: match.data.games.map((entry, index) => ({
      id: entry.id,
      label: `Game ${index + 1}`,
    })),
    ...presentation,
    formatName: format ?? "",
    turnStarts: line.turnStarts,
    framePending: frame.isPlaceholderData || frame.isPending,
    gameIndex: index,
    chooseGame,
    seatNames,
    prints,
    faceOf: (object) => visiblePrint(prints, object)?.url ?? undefined,
    snapshot: frame.data ?? null,
    step,
    steps: history.isPending ? 0 : line.steps.length,
    go: (to) => setStep(Math.max(0, Math.min(last, to))),
    nextTurn: () => setStep((at) => nextTurn(line, at)),
    previousTurn: () => setStep((at) => previousTurn(line, at)),
    everyHand: canReveal ? full : null,
    setEveryHand,
    notice:
      history.isError || frame.isError
        ? "Part of this game couldn’t be read."
        : !history.isPending && line.steps.length === 0
          ? "This game has nothing to replay."
          : null,
  };
}
