import { useMemo, useState } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import {
  cardArtProfileSchema,
  matchDetailSchema,
} from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  resolvePortraitSealId,
  type RankBadgeInput,
} from "@spellwake/rank-emblem/spec";
import type { Portrait } from "../account/account-sources";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { useDeckFormats } from "../data/deck-commands";
import { scryfallImage } from "../data/scryfall-images";
import { seatRows } from "../league/history-read";
import { botPortraitForTier } from "../routes/events/TableAvatar";
import { gameRows } from "./match-series";
import type { SeatBadgeDisplay } from "./match-sources";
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
    rawSeats: Array<Record<string, unknown>>;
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
      const seatItems = items(seats.data);
      return {
        detail: matchDetailSchema.parse(detail.data),
        seats: seatRows(seatItems),
        rawSeats: seatItems.filter(
          (entry): entry is Record<string, unknown> =>
            typeof entry === "object" && entry !== null,
        ),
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
      everyHand && serverPolicy.revealHandsAfterDelay,
      serverPolicy.delaySeconds,
    ],
    enabled: read && !!game?.contextId,
    refetchInterval: 1000,
    gcTime: 0,
    retry: false,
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

  const snapshot = liveView.isError ? null : liveView.data ?? null;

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

  const seatPortraitIds = useMemo(() => {
    const ids = new Set<string>();
    for (const raw of match.data?.rawSeats ?? []) {
      const parsed = cardArtProfileSchema.safeParse(raw["cardArtProfile"]);
      if (parsed.success) ids.add(parsed.data.printingId);
    }
    return [...ids].sort();
  }, [match.data?.rawSeats]);

  const seatPortraitUrls = useQuery({
    queryKey: ["spectator-seat-art", owner?.accountId, seatPortraitIds.join(",")],
    enabled: read && seatPortraitIds.length > 0,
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

  const seatBadges = useMemo(() => {
    const map = new Map<string, SeatBadgeDisplay>();
    const isCompetitive = match.data?.detail.match.competitive === true;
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
    for (const raw of match.data?.rawSeats ?? []) {
      const seatId =
        typeof raw["seatId"] === "string"
          ? raw["seatId"]
          : typeof raw["id"] === "string"
            ? raw["id"]
            : null;
      if (!seatId) continue;
      if (raw["controllerKind"] === "ai" || raw["isAi"] === true) {
        const tier = typeof raw["aiTier"] === "string" ? raw["aiTier"] : null;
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
  }, [
    match.data?.rawSeats,
    match.data?.detail.match.competitive,
    seatPortraitUrls.data,
  ]);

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
    gameIndex: Math.min(gameIndex, Math.max(0, playableGames.length - 1)),
    chooseGame: setGameIndex,
    seatNames,
    ...(seatBadges.size > 0 ? { seatBadges } : {}),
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
