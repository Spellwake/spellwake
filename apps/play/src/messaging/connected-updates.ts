import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQueries, useQuery } from "@tanstack/react-query";
import {
  identifierSchema,
  notificationPageSchema,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { useInventoryGap } from "../collection/connected-inventory";
import { ownerBearer } from "../data/account";
import { lobbyLocation } from "../data/room-invite";
import { tableInviteLocation } from "../data/table-invite";
import { tradePath } from "../trade/trade-sources";
import type { UpdatesSource } from "./updates-source";
import { named, otherParty, targetOf, updates } from "./updates";

const CLEARED_PREFIX = "spellwake.cleared-updates.v1:";

function readCleared(accountId: string | null): ReadonlySet<string> {
  if (!accountId) return new Set();
  try {
    const raw = window.localStorage.getItem(`${CLEARED_PREFIX}${accountId}`);
    if (!raw) return new Set();
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? new Set(parsed.filter((v): v is string => typeof v === "string"))
      : new Set();
  } catch {
    return new Set();
  }
}

function writeCleared(accountId: string, ids: ReadonlySet<string>): void {
  try {
    window.localStorage.setItem(
      `${CLEARED_PREFIX}${accountId}`,
      JSON.stringify([...ids].slice(-500)),
    );
  } catch {
    // Ignore storage quota errors.
  }
}

const HAS_SOLD_DETAILS = /\bsold for [0-9]/i;

const formatCoins = (raw: string): string => {
  const n = Number(raw);
  return Number.isFinite(n) ? n.toLocaleString("en-US") : raw;
};

/** The most pages of updates read: five hundred. */
const MOST_PAGES = 5;
/** How often the header learns of new updates. */
const POLL_MS = 20_000;

/**
 * The account's updates: game invitations, trade offers, accepted trades and
 * sold listings. They are read once a minute so the header can show that
 * something is new. A game invitation names its host by account, so the name
 * is read separately and the line is worded without it until it arrives.
 * Opening the Updates thread marks what it shows as read; those stay marked
 * new until the thread is left, so the visit that read them can tell.
 */
export function useConnectedUpdates(enrichDetails = true): UpdatesSource {
  const gap = useInventoryGap();
  const navigate = useNavigate();
  const { state, services } = useAccount();
  const session = state.status === "ready" ? state.session : null;
  const owner = useMemo(
    () =>
      session?.accountId ? { ...session, accountId: session.accountId } : null,
    [session],
  );
  const maxPages = enrichDetails ? MOST_PAGES : 1;
  const read = useQuery<{ items: unknown[]; unread: number }>({
    queryKey: ["updates", owner?.accountId, owner?.sessionId, maxPages],
    enabled: !!owner && !!services,
    refetchInterval: POLL_MS,
    placeholderData: (previousData, previousQuery) =>
      previousQuery?.queryKey[1] === owner?.accountId &&
      previousQuery?.queryKey[2] === owner?.sessionId
        ? previousData
        : undefined,
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to see updates.");
      const bearer = await ownerBearer(services, owner);
      const items: unknown[] = [];
      let after: string | null = null;
      let unread = 0;
      for (let page = 0; page < maxPages; page += 1) {
        const result = await services.api.notifications(
          bearer,
          after,
          100,
          signal,
        );
        if (result.status !== "success")
          throw new Error("Updates unavailable.");
        const parsed = notificationPageSchema.parse(result.data);
        if (page === 0) unread = Number(parsed.unreadCount);
        items.push(...parsed.items);
        after = parsed.nextCursor;
        if (!after) break;
      }
      return { items, unread };
    },
  });
  const [shownNew, setShownNew] = useState<ReadonlySet<string>>(new Set());
  const [clearedIds, setClearedIds] = useState<ReadonlySet<string>>(() =>
    readCleared(owner?.accountId ?? null),
  );
  useEffect(() => {
    setClearedIds(readCleared(owner?.accountId ?? null));
  }, [owner?.accountId]);

  const dismissIds = useCallback(
    (ids: readonly string[]) => {
      if (!owner || ids.length === 0) return;
      setClearedIds((current) => {
        const next = new Set(current);
        let changed = false;
        for (const id of ids) {
          if (!next.has(id)) {
            next.add(id);
            changed = true;
          }
        }
        if (changed) writeCleared(owner.accountId, next);
        return changed ? next : current;
      });
    },
    [owner],
  );

  const [notice, setNotice] = useState<string | null>(null);
  const marking = useRef(false);
  const sent = useMemo(
    () =>
      updates(read.data?.items ?? []).filter(
        (update) => !clearedIds.has(update.id),
      ),
    [read.data, clearedIds],
  );
  const hosts = useMemo(
    () =>
      enrichDetails
        ? [...new Set(sent.flatMap((update) => update.fromId ?? []))]
        : [],
    [enrichDetails, sent],
  );
  const names = useQueries({
    queries: hosts.map((accountId) => ({
      queryKey: ["player-name", owner?.accountId, accountId],
      enabled: enrichDetails && !!owner && !!services,
      staleTime: 60_000,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) throw new Error("Sign in to see updates.");
        const result = await services.api.playerProfile(
          await ownerBearer(services, owner),
          owner.accountId,
          accountId,
          signal,
        );
        if (result.status !== "success") throw new Error("Name unavailable.");
        return [accountId, result.data.person.username] as const;
      },
    })),
    combine: (results) =>
      new Map(results.flatMap((result) => (result.data ? [result.data] : []))),
  });
  const soldListingIds = useMemo(
    () =>
      enrichDetails
        ? [
            ...new Set(
              sent
                .filter(
                  (update) =>
                    update.kind === "sold" &&
                    !HAS_SOLD_DETAILS.test(update.text) &&
                    identifierSchema.safeParse(update.sourceRef).success,
                )
                .map((update) => update.sourceRef),
            ),
          ]
        : [],
    [enrichDetails, sent],
  );
  const soldDetails = useQueries({
    queries: soldListingIds.map((listingId) => ({
      queryKey: ["sold-listing-update", owner?.accountId, listingId],
      enabled: enrichDetails && !!owner && !!services,
      staleTime: 5 * 60_000,
      retry: 0,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return null;
        const bearer = await ownerBearer(services, owner);
        const res = await services.api.marketListing(
          bearer,
          owner.accountId,
          listingId,
          signal,
        );
        if (res.status !== "success") return null;
        const { listing } = res.data;
        const { asset } = listing;
        let itemName = "Marketplace item";
        if (asset.kind === "card") {
          const { printingId } = asset;
          const cat = await services.api
            .catalogue(
              bearer,
              { definitionIds: [], printingIds: [printingId] },
              signal,
            )
            .catch(() => null);
          if (cat?.status === "success") {
            const printing = cat.data.printings.find(
              (p) => p.id === printingId,
            );
            const card = printing
              ? cat.data.cards.find((c) => c.id === printing.definitionId)
              : cat.data.cards[0];
            if (card?.name) itemName = card.name;
          }
        } else if (asset.kind === "pack") {
          const { recipeId } = asset;
          const packs = await services.api
            .packProducts(bearer, owner.accountId, null, signal)
            .catch(() => null);
          const product =
            packs?.status === "success"
              ? packs.data.items.find(
                  (p) => p.id === recipeId || p.productId === recipeId,
                )
              : null;
          itemName = product?.name ?? "Booster pack";
        }
        const totalQty = Number(listing.quantity);
        if (listing.state !== "sold") {
          const remainingQty = Number(listing.remainingQuantity);
          const soldQty =
            Number.isFinite(totalQty) && Number.isFinite(remainingQty)
              ? Math.max(0, totalQty - remainingQty)
              : 0;
          const totalCoins = Number(listing.totalPrice);
          if (soldQty > 0 && Number.isFinite(totalCoins) && totalQty > 0) {
            const partialCoins = Math.round((totalCoins / totalQty) * soldQty);
            const prefix = soldQty > 1 ? `${soldQty}× ` : "";
            return [
              listingId,
              `${prefix}${itemName} sold for ${formatCoins(String(partialCoins))}`,
            ] as const;
          }
          return [listingId, `${itemName} partially sold`] as const;
        }
        const prefix =
          Number.isFinite(totalQty) && totalQty > 1 ? `${totalQty}× ` : "";
        const price = formatCoins(
          listing.participant?.paidCoins ?? listing.totalPrice,
        );
        return [listingId, `${prefix}${itemName} sold for ${price}`] as const;
      },
    })),
    combine: (results) =>
      new Map(results.flatMap((result) => (result.data ? [result.data] : []))),
  });
  const inviteEventIds = useMemo(
    () =>
      enrichDetails
        ? [
            ...new Set(
              sent
                .filter(
                  (update) =>
                    update.kind === "game-invite" && Boolean(update.eventId),
                )
                .map((update) => update.eventId!),
            ),
          ]
        : [],
    [enrichDetails, sent],
  );
  const inviteDetails = useQueries({
    queries: inviteEventIds.map((eventId) => ({
      queryKey: ["update-event-invite", owner?.accountId, eventId],
      enabled: enrichDetails && !!owner && !!services,
      staleTime: 30_000,
      retry: 0,
      queryFn: async ({
        signal,
      }: {
        signal: AbortSignal;
      }): Promise<readonly [string, { endedLabel: string | null; title: string | null }] | null> => {
        if (!owner || !services) return null;
        const preview = await services.tableInvites
          .preview({ eventId, inviteCode: null }, signal)
          .catch(() => undefined);
        if (preview === undefined) return null;
        if (preview === null) {
          return [eventId, { endedLabel: "Ended", title: null }];
        }
        if (preview.state === "full") {
          return [eventId, { endedLabel: "Table full", title: null }];
        }
        if (preview.state === "seated") {
          return [eventId, { endedLabel: "Joined", title: null }];
        }
        if (preview.state === "available") {
          return [eventId, { endedLabel: null, title: preview.event.title }];
        }
        return [eventId, { endedLabel: "Ended", title: null }];
      },
    })),
    combine: (results) =>
      new Map(results.flatMap((result) => (result.data ? [result.data] : []))),
  });
  const list = useMemo(
    () =>
      sent.map((update) => {
        const base = named(update, names);
        const soldText =
          base.kind === "sold" ? soldDetails.get(base.sourceRef) : undefined;
        const inviteInfo =
          base.kind === "game-invite" && base.eventId
            ? inviteDetails.get(base.eventId)
            : undefined;
        const inviteText =
          inviteInfo?.title && base.fromId && names.has(base.fromId)
            ? `${names.get(base.fromId)} invited you to ${inviteInfo.title}`
            : undefined;
        return {
          ...base,
          ...(soldText ? { text: soldText } : inviteText ? { text: inviteText } : {}),
          ...(inviteInfo?.endedLabel
            ? { inviteStatusLabel: inviteInfo.endedLabel }
            : {}),
          isNew: update.isNew || shownNew.has(update.id),
        };
      }),
    [sent, names, soldDetails, inviteDetails, shownNew],
  );
  const refetch = read.refetch;
  const markSeen = useCallback(() => {
    if (!owner || !services || marking.current) return;
    const allUnreadIds = updates(read.data?.items ?? [])
      .filter((u) => u.isNew)
      .map((u) => u.id);
    if (allUnreadIds.length === 0) return;
    marking.current = true;
    void (async () => {
      try {
        const bearer = await ownerBearer(services, owner);
        for (let at = 0; at < allUnreadIds.length; at += 100) {
          const chunk = allUnreadIds.slice(at, at + 100);
          const res = await services.api
            .markNotificationsRead(bearer, {
              requestId: crypto.randomUUID(),
              notificationIds: chunk,
            })
            .catch(() => null);
          if (res?.status === "success") {
            setShownNew((current) => new Set([...current, ...chunk]));
          } else {
            break;
          }
        }
      } finally {
        marking.current = false;
        void refetch();
      }
    })();
  }, [owner, services, read.data, refetch]);
  const clearAll = useCallback(() => {
    const ids = sent.map((u) => u.id);
    if (ids.length === 0) return;
    dismissIds(ids);
    if (!owner || !services) return;
    const unreadIds = sent.filter((u) => u.isNew).map((u) => u.id);
    if (unreadIds.length === 0) return;
    void (async () => {
      const bearer = await ownerBearer(services, owner);
      for (let at = 0; at < unreadIds.length; at += 100) {
        const chunk = unreadIds.slice(at, at + 100);
        const res = await services.api
          .markNotificationsRead(bearer, {
            requestId: crypto.randomUUID(),
            notificationIds: chunk,
          })
          .catch(() => null);
        if (res?.status === "success") {
          setShownNew((current) => new Set([...current, ...chunk]));
        }
      }
      void refetch();
    })();
  }, [sent, owner, services, dismissIds, refetch]);

  const open = useCallback(
    (update: (typeof list)[number]) => {
      const target = targetOf(update);
      if (!target || !owner || !services) return;
      setNotice(null);
      if (target.to === "listings") {
        dismissIds([update.id]);
        void navigate("/market/my-market");
        return;
      }
      if (target.to === "crucible") {
        dismissIds([update.id]);
        void navigate("/crucible?tab=updates");
        return;
      }
      if (target.to === "table") {
        void navigate(tableInviteLocation({ eventId: target.eventId, inviteCode: null }));
        return;
      }
      if (target.to === "game") {
        // The invitation is this account's own: joining needs no link. Only a
        // member may read the room, which says whose decks its lobby plays with.
        void (async () => {
          const bearer = await ownerBearer(services, owner);
          const joined = await services.api
            .joinRoom(bearer, target.roomId, {
              requestId: crypto.randomUUID(),
              token: null,
            })
            .catch(() => null);
          if (joined?.status !== "success") {
            setNotice(
              !joined || joined.status === "error"
                ? "Couldn’t open that game right now. Try again."
                : "capacity" in joined.data
                  ? "That game is full."
                  : "session" in joined.data || "account" in joined.data
                    ? "Couldn’t join that game right now."
                    : "That game is no longer open.",
            );
            return;
          }
          const room = await services.api
            .roomDetail(bearer, owner.accountId, target.roomId)
            .catch(() => null);
          if (room?.status === "success") {
            dismissIds([update.id]);
            void navigate(lobbyLocation(room.data.room.mode, target.roomId));
          } else {
            setNotice(
              !room || room.status === "error"
                ? "Couldn’t load that game right now. Try again."
                : "That game is no longer open.",
            );
          }
        })();
        return;
      }
      void (async () => {
        const bearer = await ownerBearer(services, owner);
        const session = await services.api
          .tradeSessionDetail(bearer, target.tradeId)
          .catch(() => null);
        if (session?.status === "success") {
          dismissIds([update.id]);
          const partnerId =
            session.data.session.initiator.id === owner.accountId
              ? session.data.session.counterparty.id
              : session.data.session.initiator.id;
          void navigate(tradePath(partnerId));
          return;
        }
        const trade = await services.api
          .trade(bearer, owner.accountId, target.tradeId)
          .catch(() => null);
        if (trade?.status === "success") {
          dismissIds([update.id]);
          void navigate(
            tradePath(otherParty(trade.data.trade, owner.accountId)),
          );
        } else {
          setNotice(
            !trade || trade.status === "error"
              ? "Couldn’t load that trade right now. Try again."
              : "This trade is no longer available.",
          );
        }
      })();
    },
    [owner, services, navigate, dismissIds],
  );
  if (gap) return { status: gap };
  if (read.isPending) return { status: "loading" };
  if (!read.data) return { status: "unavailable" };
  return {
    status: "ready",
    items: list,
    // Seen this visit or cleared: no longer counted as unread.
    unread: sent.filter((update) => update.isNew && !shownNew.has(update.id))
      .length,
    markSeen,
    clearAll,
    open,
    notice,
  };
}
