import { useEffect } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { identifierSchema } from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  resolvePortraitSealId,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import { scryfallImage } from "../data/scryfall-images";
import type { Portrait } from "./account-sources";
import { defaultPortraitForSeed } from "./default-portrait";
import { seal2dUrl } from "./seal-assets";

type AccountServices = NonNullable<ReturnType<typeof useAccount>["services"]>;
type AccountOwner = Parameters<typeof ownerBearer>[1];

const preloadedImageUrls = new Set<string>();

/** Warms the browser image cache and decodes a URL off the main thread once. */
export function preloadImageUrl(url: string | null | undefined): void {
  if (!url || typeof Image === "undefined" || preloadedImageUrls.has(url)) {
    return;
  }
  preloadedImageUrls.add(url);
  const img = new Image();
  img.decoding = "async";
  img.src = url;
  if (typeof img.decode === "function") {
    void img.decode().catch(() => {});
  }
}

export type ResolvedPublicPlayerIdentity = {
  portrait: Portrait | null;
  sealId: PortraitSealId;
};

async function fetchPublicPlayerIdentity(
  services: AccountServices,
  owner: AccountOwner,
  playerId: string,
  signal?: AbortSignal,
): Promise<ResolvedPublicPlayerIdentity> {
  const bearer = await ownerBearer(services, owner);
  const profileRes = await services.api.playerPublicSummary(
    bearer,
    playerId,
    signal,
  );
  if (profileRes.status !== "success") {
    const fallbackPortrait = defaultPortraitForSeed(playerId);
    const fallback: ResolvedPublicPlayerIdentity = {
      portrait: fallbackPortrait,
      sealId: DEFAULT_UNBADGED_SEAL_ID,
    };
    preloadImageUrl(fallbackPortrait.artUrl);
    preloadImageUrl(seal2dUrl(fallback.sealId));
    return fallback;
  }
  const summary = profileRes.data;
  const sealId = resolvePortraitSealId({
    context: "casual",
    selectedBadge: summary.selectedBadge,
    activePatreonTier:
      summary.supporterTier ?? (summary.supporter ? "initiate" : null),
    highestRank: summary.highestRank ?? null,
    formatRank: null,
  });
  preloadImageUrl(seal2dUrl(sealId));
  const art = parseCardArtProfile(summary.cardArtProfile);
  if (!art) {
    const fallbackPortrait = defaultPortraitForSeed(playerId);
    preloadImageUrl(fallbackPortrait.artUrl);
    return { portrait: fallbackPortrait, sealId };
  }
  const catRes = await services.api.catalogue(
    bearer,
    { definitionIds: [], printingIds: [art.printingId] },
    signal,
  );
  const ref =
    catRes.status === "success"
      ? catRes.data.printings.find((p) => p.id === art.printingId)
          ?.externalPrintingRef
      : undefined;
  const portrait = buildPortraitFromRef(art, ref ?? art.printingId);
  if (portrait?.artUrl) {
    preloadImageUrl(portrait.artUrl);
  }
  return { portrait, sealId };
}

export const cardArtProfileReadSchema = z.object({
  printingId: identifierSchema,
  cropX: z.number(),
  cropY: z.number(),
  scale: z.number(),
});

export type ParsedCardArtProfile = z.infer<typeof cardArtProfileReadSchema>;

export function parseCardArtProfile(raw: unknown): ParsedCardArtProfile | null {
  const parsed = cardArtProfileReadSchema.safeParse(raw);
  return parsed.success ? parsed.data : null;
}

export function buildPortraitFromRef(
  profile: ParsedCardArtProfile | null,
  externalPrintingRef: string | undefined,
): Portrait | null {
  if (!profile || !externalPrintingRef) return null;
  const artUrl = scryfallImage(externalPrintingRef, "art_crop");
  if (!artUrl) return null;
  return {
    artUrl,
    crop: {
      x: profile.cropX,
      y: profile.cropY,
      scale: profile.scale,
    },
  };
}

/**
 * Resolves a player's public portrait artwork and 27-seal badge ID from
 * `/v1/players/{id}/profile` (`playerPublicSummary`) + `/v1/catalogue`.
 * Returns null portrait and `DEFAULT_UNBADGED_SEAL_ID` while loading or unset.
 */
export function usePublicPlayerIdentity(playerId: string | null): {
  portrait: Portrait | null;
  sealId: PortraitSealId;
  isLoading: boolean;
} {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const query = useQuery({
    queryKey: ["public-player-identity", owner?.accountId, playerId],
    enabled: Boolean(
      owner &&
        services &&
        playerId &&
        identifierSchema.safeParse(playerId).success,
    ),
    staleTime: 5 * 60_000,
    retry: 0,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !playerId) {
        return { portrait: null, sealId: DEFAULT_UNBADGED_SEAL_ID };
      }
      return fetchPublicPlayerIdentity(services, owner, playerId, signal);
    },
  });

  return {
    ...(query.data ?? {
      portrait: null,
      sealId: DEFAULT_UNBADGED_SEAL_ID,
    }),
    isLoading: query.isPending && query.fetchStatus === "fetching",
  };
}

/**
 * Prefetches public player identities (portrait card art + 2D seal badge) in
 * the background so opening Messages & Notifications renders immediately with
 * zero pop-in.
 */
export function usePrefetchPublicPlayerIdentities(
  playerIds: readonly string[],
): void {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const key = playerIds.join(",");
  useEffect(() => {
    if (!owner || !services || playerIds.length === 0) return;
    preloadImageUrl(seal2dUrl(DEFAULT_UNBADGED_SEAL_ID));
    for (const playerId of playerIds) {
      if (!identifierSchema.safeParse(playerId).success) continue;
      void queryClient.prefetchQuery({
        queryKey: ["public-player-identity", owner.accountId, playerId],
        staleTime: 5 * 60_000,
        queryFn: ({ signal }) =>
          fetchPublicPlayerIdentity(services, owner, playerId, signal),
      });
    }
    // `key` captures the exact ordered set of player IDs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [owner?.accountId, services, queryClient, key]);
}
