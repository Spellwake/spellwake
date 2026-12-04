import { useQuery } from "@tanstack/react-query";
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
      const bearer = await ownerBearer(services, owner);
      const profileRes = await services.api.playerPublicSummary(
        bearer,
        playerId,
        signal,
      );
      if (profileRes.status !== "success") {
        return { portrait: null, sealId: DEFAULT_UNBADGED_SEAL_ID };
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
      const art = parseCardArtProfile(summary.cardArtProfile);
      if (!art) {
        return { portrait: null, sealId };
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
      return {
        portrait: buildPortraitFromRef(art, ref ?? art.printingId),
        sealId,
      };
    },
  });

  return (
    query.data ?? {
      portrait: null,
      sealId: DEFAULT_UNBADGED_SEAL_ID,
    }
  );
}
