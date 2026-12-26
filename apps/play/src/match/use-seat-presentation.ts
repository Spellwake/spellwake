import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  cardArtProfileSchema,
  type PlayerPresentation,
  type AppearanceSelection,
} from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  resolvePortraitSealId,
  type RankBadgeInput,
} from "@spellwake/rank-emblem/spec";
import type { Portrait } from "../account/account-sources";
import { defaultPortraitForSeed } from "../account/default-portrait";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { scryfallImage } from "../data/scryfall-images";
import { formatBotName } from "../lib/bot-names";
import type { seatRows } from "../league/history-read";
import { botPortraitForTier } from "../routes/events/TableAvatar";

type Seat = Record<string, unknown>;

export function rawMatchSeats(items: readonly unknown[]): Seat[] {
  return items.filter(
    (entry): entry is Seat => typeof entry === "object" && entry !== null,
  );
}

export function useSeatBadges(
  seats: readonly Seat[] | undefined,
  competitive: boolean,
  bots?: ReadonlyMap<string, { tier: string | null }>,
) {
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = session?.accountId
    ? { ...session, accountId: session.accountId }
    : null;
  const seatPortraitIds = useMemo(() => {
    const ids = new Set<string>();
    for (const raw of seats ?? []) {
      const parsed = cardArtProfileSchema.safeParse(raw["cardArtProfile"]);
      if (parsed.success) ids.add(parsed.data.printingId);
    }
    return [...ids].sort();
  }, [seats]);

  const seatPortraitUrls = useQuery({
    queryKey: ["match-seat-art", owner?.accountId, seatPortraitIds.join(",")],
    enabled: !!owner && !!services && seatPortraitIds.length > 0,
    staleTime: 10 * 60_000,
    retry: 3,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return new Map<string, string>();
      const res = await services.api.cardMetadata(
        await ownerBearer(services, owner),
        { printingIds: seatPortraitIds },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Could not load match seat portraits.");
      }
      const map = new Map<string, string>();
      for (const p of res.data.printings) {
        const url =
          scryfallImage(p.externalPrintingRef, "art_crop") ?? p.imageUrl;
        if (url) map.set(p.printingId, url);
      }
      return map;
    },
  });

  const seatBadges = useMemo(() => {
    const map = new Map<
      string,
      {
        portrait: Portrait | null;
        sealId: ReturnType<typeof resolvePortraitSealId>;
      }
    >();
    const isCompetitive = competitive === true;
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
    for (const raw of seats ?? []) {
      const seatId =
        typeof raw["seatId"] === "string"
          ? raw["seatId"]
          : typeof raw["id"] === "string"
            ? raw["id"]
            : null;
      if (!seatId) continue;
      if (raw["controllerKind"] === "ai" || raw["isAi"] === true) {
        const tier =
          bots?.get(seatId)?.tier ??
          (typeof raw["aiTier"] === "string" ? raw["aiTier"] : null);
        map.set(seatId, {
          portrait: botPortraitForTier(tier),
          sealId: DEFAULT_UNBADGED_SEAL_ID,
        });
        continue;
      }
      if (raw["controllerKind"] !== "human") continue;
      const person = raw["person"] as { id?: unknown; username?: unknown } | null;
      const accountSeed =
        typeof person?.id === "string"
          ? person.id
          : typeof raw["accountId"] === "string"
            ? raw["accountId"]
            : typeof person?.username === "string"
              ? person.username
              : seatId;
      const art = cardArtProfileSchema.safeParse(raw["cardArtProfile"]);
      const artUrl = art.success
        ? (seatPortraitUrls.data?.get(art.data.printingId) ?? null)
        : null;
      const portrait: Portrait =
        art.success && artUrl
          ? {
              artUrl,
              crop: {
                x: art.data.cropX,
                y: art.data.cropY,
                scale: art.data.scale,
              },
            }
          : defaultPortraitForSeed(accountSeed);
      const sealId = resolvePortraitSealId({
        context: isCompetitive ? "competitive" : "casual",
        selectedBadge:
          typeof raw["selectedBadge"] === "string"
            ? raw["selectedBadge"]
            : null,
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
  }, [bots, seats, seatPortraitUrls.data, competitive]);

  return seatBadges;
}

export function seatPetIds(
  appearances: ReadonlyMap<string, AppearanceSelection>,
) {
  const pets = new Map<string, string>();
  for (const [seatId, appearance] of appearances) {
    if (appearance.petId) pets.set(seatId, appearance.petId);
  }
  return pets;
}

export function seatAppearanceMap(
  presentation: PlayerPresentation | null | undefined,
) {
  return new Map(
    presentation?.seats.map(({ seatId, appearance }) => [seatId, appearance]),
  );
}

export function viewerName(seat: ReturnType<typeof seatRows>[number]) {
  return (
    seat.person?.username ??
    (seat.controllerKind === "ai"
      ? formatBotName(seat.lobbyParticipantId ?? seat.id, seat.aiTier)
      : "")
  );
}

export function useViewerSeats(
  matchId: string,
  seats: readonly Seat[] | undefined,
  competitive: boolean,
) {
  const { state, services } = useAccount();
  const accountId = state.status === "ready" ? state.session.accountId : null;
  const seatBadges = useSeatBadges(seats, competitive);
  const presentation = useQuery({
    queryKey: ["match-appearances", accountId, matchId],
    enabled: !!accountId && !!services?.matchAppearances && !!seats,
    queryFn: ({ signal }) =>
      services?.matchAppearances?.(matchId, signal) ?? null,
    staleTime: 60_000,
  });
  return useMemo(() => {
    const seatAppearances = seatAppearanceMap(presentation.data);
    return {
      seatBadges,
      seatAppearances,
      seatPets: seatPetIds(seatAppearances),
    };
  }, [presentation.data, seatBadges]);
}
