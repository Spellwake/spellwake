import { useEffect, useMemo, useState } from "react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { isTauri } from "@tauri-apps/api/core";
import { openExternalUrl } from "../lib/external-url";
import { parseAsString, useQueryStates } from "nuqs";
import {
  cardArtProfileSchema,
  identifierSchema,
  type AccountSession,
  type CardArtProfile,
} from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  formatRankLabel,
  parsePatreonTier,
  parsePortraitBadgeSelection,
  parseRankTier,
  pickHighestRank,
  rankToSealId,
  resolvePortraitSealId,
  type PortraitSealId,
  type RankBadgeInput,
} from "@spellwake/rank-emblem/spec";
import { useAccount } from "../auth/AccountProvider";
import type { ApplicationServices } from "../auth/services";
import { ownerBearer, useAccountSummary, useOwnProfile } from "../data/account";
import { useCosmeticCatalogue, usePurchaseHistory } from "../data/cosmetics";
import { useDeckFormats } from "../data/deck-commands";
import { useConfirmedDeletion } from "../data/deletion";
import { scryfallImage } from "../data/scryfall-images";
import { defaultPortraitForSeed } from "./default-portrait";
import { useSocialStatus } from "../data/social";
import { useSocialSlotCommand } from "../data/social-commands";
import type { SocialIntent } from "../data/social-journal";
import { failed, succeeded } from "../decks/deck-sources";
import type {
  AccountSettingsSource,
  BadgeChoice,
  OwnIdentity,
  Portrait,
  PublicProfileSource,
  RankRow,
} from "./account-sources";
import { usePatreonLink } from "./connected-patreon";
import { CENTRED } from "./portrait-crop";
import { purchaseRows } from "./purchase-rows";
import { useScryfallArtSearch } from "./scryfall-art-search";
import { seal2dUrl } from "./seal-assets";

export type RegisteredSession = AccountSession & { accountId: string };

function parseCardArt(raw: unknown): CardArtProfile | null {
  const parsed = cardArtProfileSchema.safeParse(raw);
  return parsed.success ? parsed.data : null;
}

function rankEmblem(
  tier: string,
  division?: number | null,
  rating?: string | number | null,
): { name: string; emblemUrl: string } | null {
  const parsedTier = parseRankTier(tier);
  if (!parsedTier) return null;
  const sealId = rankToSealId({ tier: parsedTier, division, rating });
  const resolved = pickHighestRank([{ tier: parsedTier, division, rating }]);
  return {
    name: formatRankLabel(parsedTier, resolved?.division ?? null),
    emblemUrl: seal2dUrl(sealId),
  };
}

/** Resolves a stored `CardArtProfile` to a cropped Scryfall portrait URL. */
function useResolvedPortrait(
  owner: RegisteredSession | null,
  services: ApplicationServices | null,
  artProfile: CardArtProfile | null,
): Portrait | null {
  const printingId = artProfile?.printingId ?? null;
  const meta = useQuery({
    queryKey: ["portrait-art", owner?.accountId, printingId],
    enabled: !!owner && !!services && !!printingId,
    staleTime: Infinity,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !printingId) return null;
      const res = await services.api.cardMetadata(
        await ownerBearer(services, owner),
        { printingIds: [printingId] },
        signal,
      );
      if (res.status === "success") {
        const hit = res.data.printings.find((p) => p.printingId === printingId);
        if (hit) {
          return (
            scryfallImage(hit.externalPrintingRef, "art_crop") ?? hit.imageUrl
          );
        }
      }
      return scryfallImage(printingId, "art_crop");
    },
  });
  if (!artProfile || !meta.data) return null;
  return {
    artUrl: meta.data,
    crop: {
      x: artProfile.cropX,
      y: artProfile.cropY,
      scale: artProfile.scale,
    },
  };
}

/** The signed-in account's own portrait and badge for the application header. */
export function useConnectedIdentity(): OwnIdentity {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.accountId
      ? (state.session as RegisteredSession)
      : null;
  const profile = useOwnProfile();
  const formatsQuery = useDeckFormats();
  const publicSummary = useQuery({
    queryKey: ["player-public-summary", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.playerPublicSummary(
        await ownerBearer(services, owner),
        owner.accountId,
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });
  const formatRankSeals = useMemo(() => {
    const out: Record<string, PortraitSealId> = {};
    const names = new Map<string, string>();
    for (const page of formatsQuery.data?.pages ?? []) {
      for (const f of page.items) names.set(f.id, f.name);
    }
    for (const entry of publicSummary.data?.ranks ?? []) {
      const sId = rankToSealId({
        tier: entry.tier,
        division: entry.division,
        rating: entry.rating,
      });
      out[entry.formatId.toLowerCase()] = sId;
      const name = names.get(entry.formatId);
      if (name) out[name.toLowerCase()] = sId;
    }
    return out;
  }, [formatsQuery.data, publicSummary.data?.ranks]);
  const artProfile =
    profile.data?.cardArtProfile ??
    parseCardArt(publicSummary.data?.cardArtProfile);
  const resolvedPortrait = useResolvedPortrait(owner, services, artProfile);
  const portrait =
    resolvedPortrait ??
    (artProfile || !owner ? null : defaultPortraitForSeed(owner.accountId));
  const activePatreonTier =
    parsePatreonTier(profile.data?.supporterTier) ??
    parsePatreonTier(publicSummary.data?.supporterTier) ??
    (profile.data?.supporter || publicSummary.data?.supporter ? "initiate" : null);
  const highestRank: RankBadgeInput | null =
    profile.data?.highestRank ??
    publicSummary.data?.highestRank ??
    pickHighestRank(publicSummary.data?.ranks);
  const rawBadge =
    profile.data?.selectedBadge ?? publicSummary.data?.selectedBadge ?? null;
  const badge: BadgeChoice = parsePortraitBadgeSelection(
    rawBadge,
    activePatreonTier,
  );
  const sealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: badge,
    activePatreonTier,
    highestRank,
  });
  return { portrait, badge, sealId, formatRankSeals };
}

/**
 * The signed-in account's settings, wired to profile art, badge, Patreon,
 * Stripe Customer Portal, purchase history, and confirmed account deletion.
 */
export function useConnectedAccountSettings(
  owner: RegisteredSession,
  services: ApplicationServices,
): AccountSettingsSource {
  const summary = useAccountSummary();
  const profile = useOwnProfile();
  const queries = useQueryClient();
  const history = usePurchaseHistory();
  const catalogue = useCosmeticCatalogue();
  const deletion = useConfirmedDeletion(owner, services);
  const patreon = usePatreonLink(owner, services);
  const publicSummary = useQuery({
    queryKey: ["player-public-summary", owner.accountId, owner.sessionId],
    queryFn: async ({ signal }) => {
      const res = await services.api.playerPublicSummary(
        await ownerBearer(services, owner),
        owner.accountId,
        signal,
      );
      if (res.status !== "success") throw new Error("Summary unavailable.");
      return res.data;
    },
  });
  const [savedBadge, setSavedBadge] = useState<BadgeChoice | null>(null);
  const [savedPortrait, setSavedPortrait] = useState<Portrait | null>(null);
  const activePatreonTier =
    patreon.tier ??
    parsePatreonTier(profile.data?.supporterTier) ??
    parsePatreonTier(publicSummary.data?.supporterTier) ??
    (patreon.link === "active" || profile.data?.supporter ? "initiate" : null);
  const highestRank: RankBadgeInput | null =
    profile.data?.highestRank ??
    publicSummary.data?.highestRank ??
    pickHighestRank(publicSummary.data?.ranks);
  const activeBadge: BadgeChoice =
    savedBadge ??
    parsePortraitBadgeSelection(
      profile.data?.selectedBadge ?? publicSummary.data?.selectedBadge,
      activePatreonTier,
    );
  const activeSealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: activeBadge,
    activePatreonTier,
    highestRank,
  });

  const currentArtProfile =
    profile.data?.cardArtProfile ??
    parseCardArt(publicSummary.data?.cardArtProfile);
  const resolvedPortrait = useResolvedPortrait(
    owner,
    services,
    currentArtProfile,
  );
  const activePortrait =
    savedPortrait ??
    resolvedPortrait ??
    (currentArtProfile ? null : defaultPortraitForSeed(owner.accountId));

  // Card artwork search for the portrait editor (Scryfall infinite scroll).
  const [artQuery, setArtQuery] = useState("");
  const scryfallArt = useScryfallArtSearch(artQuery);

  // Purchases are named from the cosmetic catalogue, which is read in full.
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = catalogue;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  const names = useMemo(
    () =>
      new Map(
        (catalogue.data?.pages ?? []).flatMap((page) =>
          page.items.map((item) => [item.id, item.name] as const),
        ),
      ),
    [catalogue.data],
  );
  const rows = useMemo(
    () =>
      purchaseRows(
        (history.data?.pages ?? []).flatMap((page) => page.items),
        names,
      ),
    [history.data, names],
  );

  if (!summary.data)
    return { status: summary.isError ? "unavailable" : "loading" };
  const isRequested =
    owner.state === "deletion_pending" ||
    summary.data.state === "deletion_pending" ||
    (deletion.saved.status === "saved" &&
      deletion.saved.value.state === "accepted");
  return {
    status: "ready",
    username: summary.data.username,
    tradeRestricted: summary.data.tradeRestricted === true,
    portrait: activePortrait,
    badge: activeBadge,
    sealId: activeSealId,
    picture: {
      search: {
        query: artQuery,
        setQuery: setArtQuery,
        state: scryfallArt.state,
        results: scryfallArt.results,
        loadMore: scryfallArt.loadMore,
        isLoadingMore: scryfallArt.isLoadingMore,
      },
      save: async (art, crop) => {
        try {
          const bearer = await ownerBearer(services, owner);
          const nextProfile: CardArtProfile = {
            printingId: art.id,
            cropX: crop.x,
            cropY: crop.y,
            scale: crop.scale,
          };
          const res = await services.api.updateProfileArt(bearer, {
            requestId: crypto.randomUUID(),
            expected: currentArtProfile,
            cardArtProfile: nextProfile,
          });
          if (res.status !== "success") {
            return failed("Couldn’t save picture.");
          }
          setSavedPortrait({ artUrl: art.artUrl, crop });
          await Promise.all([
            queries.invalidateQueries({
              queryKey: ["own-profile", owner.accountId],
            }),
            queries.invalidateQueries({
              queryKey: ["player-public-summary", owner.accountId],
            }),
          ]);
          return succeeded(undefined);
        } catch {
          return failed("Couldn’t reach the server.");
        }
      },
    },
    badges: {
      activePatreonTier,
      highestRank,
      save: async (choice) => {
        try {
          const bearer = await ownerBearer(services, owner);
          const res = await services.api.setProfileBadge(
            bearer,
            choice === "none" ? null : choice,
          );
          if (res.status !== "success") {
            return failed("Couldn’t save frame choice.");
          }
          setSavedBadge(choice);
          await Promise.all([
            queries.invalidateQueries({
              queryKey: ["own-profile", owner.accountId],
            }),
            queries.invalidateQueries({
              queryKey: ["player-public-summary", owner.accountId],
            }),
          ]);
          return succeeded(undefined);
        } catch {
          return failed("Couldn’t reach the server.");
        }
      },
    },
    patreon,
    billing: {
      manage: async () => {
        try {
          const bearer = await ownerBearer(services, owner);
          const returnUrl = isTauri()
            ? "https://app.spellwake.com/collection/decks"
            : window.location.href;
          const res = await services.api.createBillingPortalSession(
            bearer,
            returnUrl,
          );
          if (res.status !== "success") {
            const noCustomer =
              res.status === "fail" &&
              "billing" in res.data &&
              res.data.billing === "no_customer";
            return failed(
              noCustomer
                ? "No billing history yet."
                : "Couldn’t open billing portal.",
            );
          }
          await openExternalUrl(res.data.url);
          return succeeded(undefined);
        } catch {
          return failed("Couldn’t reach the server.");
        }
      },
      purchases: {
        // A failed read keeps the rows it already has and is never shown as empty.
        state: history.data ? "ready" : history.isError ? "failed" : "loading",
        rows,
        loadMore:
          history.hasNextPage && !history.isFetchingNextPage
            ? () => void history.fetchNextPage()
            : null,
      },
    },
    deletion: {
      state: isRequested ? "requested" : "none",
      request: async () => {
        try {
          await deletion.mutation.mutateAsync();
          return succeeded(undefined);
        } catch {
          // A request that got no answer may still have been received.
          return failed("Couldn’t confirm deletion.");
        }
      },
    },
  };
}

const OVERLAY_QUERY_PARSERS = {
  messages: parseAsString,
  player: parseAsString,
};

/** Public profile dialog data for any player ID in a connected build. */
export function useConnectedPublicProfile(
  playerId: string,
  owner: RegisteredSession,
  services: ApplicationServices,
): PublicProfileSource {
  const isValidId = identifierSchema.safeParse(playerId).success;
  const [, setOverlayParams] = useQueryStates(OVERLAY_QUERY_PARSERS);
  const formatsQuery = useDeckFormats();
  const socialStatus = useSocialStatus(
    isValidId && playerId !== owner.accountId ? playerId : null,
    isValidId && playerId !== owner.accountId,
  );
  const runSocialSlot = useSocialSlotCommand();
  const summary = useQuery({
    queryKey: ["player-public-summary", owner.accountId, playerId],
    enabled: isValidId,
    placeholderData: keepPreviousData,
    retry: 2,
    queryFn: async ({ signal }) => {
      const res = await services.api.playerPublicSummary(
        await ownerBearer(services, owner),
        playerId,
        signal,
      );
      if (res.status === "fail") return null;
      if (res.status !== "success") throw new Error("Profile failed.");
      return res.data;
    },
  });
  const artProfile = parseCardArt(summary.data?.cardArtProfile);
  const portrait = useResolvedPortrait(owner, services, artProfile);
  const formatNames = useMemo(
    () =>
      new Map(
        (formatsQuery.data?.pages ?? []).flatMap((page) =>
          page.items.map((format) => [format.id, format.name] as const),
        ),
      ),
    [formatsQuery.data],
  );

  if (!isValidId) return { status: "unavailable" };
  if (summary.isPending) return { status: "loading" };
  if (summary.isError && !summary.data) return { status: "failed" };
  if (!summary.data || summary.data.person.isDeleted)
    return { status: "unavailable" };

  const ranks: RankRow[] = summary.data.ranks.flatMap((entry) => {
    const format = formatNames.get(entry.formatId);
    const parsedRating = Number(entry.rating);
    if (!format || !Number.isFinite(parsedRating)) return [];
    return [
      {
        format,
        tier: rankEmblem(entry.tier, entry.division, entry.rating),
        rating: parsedRating,
        record: null,
      },
    ];
  });
  const activePatreonTier =
    parsePatreonTier(summary.data.supporterTier) ??
    (summary.data.supporter ? "initiate" : null);
  const highestRank: RankBadgeInput | null =
    summary.data.highestRank ?? pickHighestRank(summary.data.ranks);
  const badge: BadgeChoice = parsePortraitBadgeSelection(
    summary.data.selectedBadge,
    activePatreonTier,
  );
  const sealId = resolvePortraitSealId({
    context: "profile",
    selectedBadge: badge,
    activePatreonTier,
    highestRank,
  });
  const socialPerson =
    playerId !== owner.accountId ? (socialStatus.data?.person ?? null) : null;
  const canMessage = socialPerson?.canContact === true;
  const socialRelationship: "friend" | "incoming" | "outgoing" | "none" =
    socialPerson?.relationship === "friend"
      ? "friend"
      : socialPerson?.relationship === "incoming_request"
        ? "incoming"
        : socialPerson?.relationship === "outgoing_request"
          ? "outgoing"
          : "none";

  return {
    status: "ready",
    accountId: playerId,
    username: summary.data.person.username,
    portrait:
      portrait ??
      (artProfile ? { artUrl: "", crop: CENTRED } : defaultPortraitForSeed(playerId)),
    badge,
    sealId,
    season: null,
    ranks,
    overallRecord: summary.data.record,
    isStale: summary.isError,
    message: canMessage
      ? async () => {
          await setOverlayParams({ player: null, messages: playerId });
          return succeeded(undefined);
        }
      : null,
    social: socialPerson
      ? {
          relationship: socialRelationship,
          isBlocked: socialPerson.isBlocked,
          act: async (action) => {
            const requestId = crypto.randomUUID();
            const isBlock = action === "block" || action === "unblock";
            const intent: SocialIntent = isBlock
              ? {
                  kind: "social",
                  input: {
                    kind: "block",
                    command: {
                      requestId,
                      otherAccountId: playerId,
                      blocked: action === "block",
                    },
                  },
                }
              : {
                  kind: "social",
                  input: {
                    kind: "friendship",
                    command: {
                      requestId,
                      otherAccountId: playerId,
                      action:
                        action === "add"
                          ? "request"
                          : action === "accept"
                            ? "accept"
                            : "remove",
                    },
                  },
                };
            const result = await runSocialSlot(
              { kind: isBlock ? "block" : "friendship", targetId: playerId },
              intent,
            );
            if (!result || result.state === "unresolved") {
              return failed("Couldn’t confirm that change.");
            }
            return result.state === "accepted"
              ? succeeded(undefined)
              : failed("Couldn’t complete that action.");
          },
        }
      : null,
  };
}

/** Fallback empty identity when signed out or unconfigured. */
export const CONNECTED_IDENTITY: OwnIdentity = {
  portrait: null,
  badge: "none",
  sealId: DEFAULT_UNBADGED_SEAL_ID,
};
