import { useMemo, useState } from "react";
import { keepPreviousData, useQueries, useQuery } from "@tanstack/react-query";
import { matchDetailSchema } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { scryfallImage } from "../data/scryfall-images";
import { seatRows } from "../league/history-read";
import { gameRows } from "./match-series";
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
  const [gameIndex, setGameIndex] = useState(0);
  const [everyHand, setEveryHand] = useState(false);

  type SpectatorMatchData = {
    detail: ReturnType<typeof matchDetailSchema.parse>;
    seats: ReturnType<typeof seatRows>;
    games: ReturnType<typeof gameRows>;
  };

  const match = useQuery<SpectatorMatchData>({
    queryKey: ["spectator-match", owner?.accountId, matchId],
    enabled: read,
    refetchInterval: (query) => {
      const games = query.state.data?.games ?? [];
      const hasContext = games.some((g) => g.contextId !== null);
      return hasContext ? 5000 : 1500;
    },
    queryFn: async ({ signal }): Promise<SpectatorMatchData> => {
      if (!owner || !services) throw new Error("Sign in to spectate.");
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
      ) {
        throw new Error("Match unavailable.");
      }
      return {
        detail: matchDetailSchema.parse(detail.data),
        seats: seatRows(items(seats.data)),
        games: gameRows(items(games.data)),
      };
    },
  });

  const playableGames = useMemo(
    () => (match.data?.games ?? []).filter((g) => g.contextId !== null),
    [match.data?.games],
  );
  const game = playableGames[gameIndex] ?? playableGames[0] ?? null;

  const liveView = useQuery({
    queryKey: [
      "spectator-live-view",
      owner?.accountId,
      game?.id,
      game?.contextId,
      everyHand,
    ],
    enabled: read && !!game?.contextId,
    refetchInterval: 1000,
    placeholderData: keepPreviousData,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !game?.contextId) return null;
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.spectatorGameView(
        bearer,
        game.id,
        game.contextId,
        everyHand && serverPolicy.revealHandsAfterDelay,
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Spectator view unavailable.");
      }
      return res.data;
    },
  });

  const snapshot = liveView.data ?? null;

  const printingIds = useMemo(() => {
    const ids = new Set<string>();
    for (const object of snapshot?.visibleObjects ?? []) {
      if (object.identity.kind === "known" && object.identity.printingId) {
        ids.add(object.identity.printingId);
      }
    }
    return [...ids].sort();
  }, [snapshot]);

  const art = useQueries({
    queries: Array.from(
      { length: Math.ceil(printingIds.length / 50) },
      (_, page) => printingIds.slice(page * 50, page * 50 + 50),
    ).map((chunk) => ({
      queryKey: ["match-card-art", owner?.accountId, chunk.join(",")],
      enabled: read && chunk.length > 0,
      staleTime: Infinity,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return [];
        const res = await services.api.cardMetadata(
          await ownerBearer(services, owner),
          { printingIds: chunk },
          signal,
        );
        if (res.status !== "success") return [];
        return res.data.printings.flatMap((p) => {
          const url =
            scryfallImage(p.externalPrintingRef, "normal") ?? p.imageUrl;
          return url ? ([[p.printingId, url]] as const) : [];
        });
      },
    })),
    combine: (results) => new Map(results.flatMap((r) => r.data ?? [])),
  });

  const seatNames = useMemo(() => {
    const map = new Map<string, string>();
    for (const seat of match.data?.seats ?? []) {
      const name = seat.person?.username
        ? seat.person.username
        : seat.controllerKind === "ai"
          ? "Spellwake Bot"
          : "";
      map.set(seat.id, name);
    }
    return map;
  }, [match.data?.seats]);

  if (state.status === "loading" || match.isPending) {
    return { status: "loading" };
  }
  if (!owner || !services || match.isError) {
    return { status: "missing" };
  }
  if (!game || (liveView.isPending && !snapshot)) {
    return { status: "loading" };
  }
  if (!snapshot) {
    return { status: "missing" };
  }

  const formatName =
    (formats.data?.pages ?? [])
      .flatMap((page) => page.items)
      .find((item) => item.id === match.data.detail.match.formatId)?.name ??
    "";

  return {
    status: "ready",
    title: formatName,
    games: playableGames.map((entry, index) => ({
      id: entry.id,
      label: `Game ${index + 1}`,
    })),
    gameIndex: Math.min(gameIndex, Math.max(0, playableGames.length - 1)),
    chooseGame: setGameIndex,
    seatNames,
    faceOf: (object) =>
      object.identity.kind === "known" && object.identity.printingId
        ? art.get(object.identity.printingId)
        : undefined,
    snapshot,
    step: 0,
    steps: 1,
    go: () => undefined,
    nextTurn: () => undefined,
    previousTurn: () => undefined,
    everyHand: serverPolicy.revealHandsAfterDelay ? everyHand : null,
    setEveryHand,
    shuffleProof: null,
    notice: liveView.isError ? "Couldn’t refresh live spectator view." : null,
  };
}
