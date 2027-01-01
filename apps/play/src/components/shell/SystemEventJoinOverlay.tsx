import { useMemo, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";
import { isTableUnavailable } from "../../data/application-api";
import { removeUnavailableTable, unavailableTableToast } from "../../routes/events/table-directory";
import { friendlyFailMessage } from "../../lib/friendly-errors";
import {
  JoinTableDialog,
  type JoinTableConfirmPayload,
} from "../../routes/events/JoinTableDialog";
import type { LimitedPackOption } from "../../routes/events/HostTableDialog";
import {
  parseTableSummary,
  type TableSummary,
} from "../../routes/events/tables-types";
import type { ActiveSystemEventSummary } from "./use-active-system-event";

/**
 * Opens JoinTableDialog right over the current page when the user clicks the
 * header's live system-event badge, instead of navigating away to `/events/:id#join`.
 * Closing returns seamlessly to the current screen; confirming joins and opens the lobby.
 */
export function SystemEventJoinOverlay({
  event,
  onClose,
}: {
  event: ActiveSystemEventSummary;
  onClose: () => void;
}): ReactElement | null {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { state, services } = useAccount();
  const { data: accountSummary } = useAccountSummary();
  const [joining, setJoining] = useState(false);

  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  function dismissUnavailableTable() {
    onClose();
    removeUnavailableTable(queryClient, event.id);
    void queryClient.invalidateQueries({ queryKey: ["shell-active-system-event"] });
    toast.error(...unavailableTableToast);
  }

  const previewQuery = useQuery({
    queryKey: ["shell-system-event-preview", event.id, owner?.accountId],
    enabled: Boolean(owner && services),
    gcTime: 0,
    retry: false,
    queryFn: async ({ signal }): Promise<TableSummary | null> => {
      if (!owner || !services) return null;
      const preview = await services.tableInvites.preview(
        { eventId: event.id, inviteCode: null },
        signal,
      );
      if (!preview) {
        dismissUnavailableTable();
        return null;
      }
      if (preview.state === "available") {
        return parseTableSummary(preview.event);
      }
      if (preview.state === "seated") {
        onClose();
        void navigate(`/events/${event.id}`);
        return null;
      }
      onClose();
      toast.error(
        preview.state === "full"
          ? "This table is full."
          : preview.state === "friends_only"
            ? "This table is for friends of the host."
            : preview.state === "private"
              ? "This table is private."
              : "This table is no longer available.",
      );
      return null;
    },
  });

  const table = previewQuery.data === undefined ? event.table ?? null : previewQuery.data;

  const formatsQuery = useQuery({
    queryKey: ["table-formats", owner?.accountId ?? "anon"],
    enabled: Boolean(owner && services && table?.formatId),
    staleTime: 5 * 60_000,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.formats(bearer, null, signal);
      return res.status === "success"
        ? res.data.items.map((f) => ({ id: f.id, name: f.name }))
        : [];
    },
  });

  const isPackLimited =
    table !== null &&
    (table.cardSource === "booster_draft" ||
      table.cardSource === "sealed_deck" ||
      table.cardSource === "prerelease_sealed");

  const packsQuery = useQuery({
    queryKey: ["shell-system-event-packs", owner?.accountId],
    enabled: Boolean(
      owner &&
        services &&
        isPackLimited &&
        table?.playMode === "collection" &&
        table?.packFundingMode !== "host_funded",
    ),
    staleTime: 60_000,
    retry: false,
    queryFn: async ({ signal }): Promise<LimitedPackOption[]> => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const [shopRes, invRes] = await Promise.all([
        services.api.supplyShop(bearer, undefined, signal),
        services.api.inventory(bearer, null, signal),
      ]);
      const ownedByProductId = new Map<string, number>();
      if (invRes.status === "success") {
        for (const item of invRes.data.items) {
          const avail = Number(item.available) || 0;
          if (avail > 0 && item.asset.kind === "sealed_product") {
            ownedByProductId.set(
              item.asset.sealedProductId,
              (ownedByProductId.get(item.asset.sealedProductId) ?? 0) + avail,
            );
          }
        }
      }
      if (shopRes.status !== "success") return [];
      const items: LimitedPackOption[] = [];
      for (const pool of shopRes.data.pools) {
        for (const prod of pool.products) {
          const isBoosterPack =
            prod.physicalModelKind === "booster_pack" &&
            prod.packEquivalentUnits === 1 &&
            !/\bsample\b/i.test(prod.title);
          const isSixPackSealedKit =
            (prod.productLine === "prerelease_pack" ||
              prod.productLine === "tournament_pack") &&
            prod.packEquivalentUnits === 6;
          items.push({
            id: prod.id,
            poolId: pool.poolId,
            setCode: pool.setCode,
            setName: pool.setName ?? null,
            title: prod.title,
            unitCoins: Number(prod.unitQuoteCoins ?? prod.basePriceCoins) || 0,
            availableQuantity: prod.availableQuantity,
            ownedQuantity: ownedByProductId.get(prod.id) ?? 0,
            packEquivalent: isSixPackSealedKit ? 6 : 1,
            entryEligibility: isBoosterPack
              ? "draft_and_sealed"
              : isSixPackSealedKit
                ? "sealed_only"
                : "prize_only",
          });
        }
      }
      return items;
    },
  });

  const formatName = useMemo(() => {
    if (!table?.formatId) return null;
    const match = (formatsQuery.data ?? []).find(
      (f) => f.id === table.formatId,
    );
    return match?.name ?? null;
  }, [formatsQuery.data, table?.formatId]);

  const coinBalance = Number.isSafeInteger(
    Number(accountSummary?.wallet.available),
  )
    ? Number(accountSummary?.wallet.available)
    : null;

  async function handleConfirm(
    target: TableSummary,
    payload: JoinTableConfirmPayload,
  ) {
    if (!owner || !services) {
      toast.error("Sign in to join a table.");
      return;
    }
    setJoining(true);
    try {
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.joinEventLobby(bearer, target.id, {
        ...(payload.ownedPacksToUse > 0
          ? { ownedPacksToUse: payload.ownedPacksToUse }
          : {}),
        ...(payload.ownedPackMix &&
        Object.keys(payload.ownedPackMix).length > 0
          ? { ownedPackMix: payload.ownedPackMix }
          : {}),
        ...(payload.poolId ? { poolId: payload.poolId } : {}),
      });
      if (res.status === "success") {
        onClose();
        void queryClient.invalidateQueries({ queryKey: ["events-list"] });
        void queryClient.invalidateQueries({
          queryKey: ["shell-active-system-event"],
        });
        void queryClient.invalidateQueries({ queryKey: ["active-session"] });
        void queryClient.invalidateQueries({ queryKey: ["account-summary"] });
        void navigate(`/events/${target.id}`);
      } else if (isTableUnavailable(res)) {
        dismissUnavailableTable();
      } else {
        const message =
          res.status === "fail"
            ? friendlyFailMessage(res.data, "Could not join table.")
            : typeof res.message === "string" && res.message.trim()
              ? res.message
              : "Could not join table.";
        toast.error(message);
        void queryClient.invalidateQueries({
          queryKey: ["shell-active-system-event"],
        });
      }
    } catch {
      toast.error("Couldn’t join the table. Try again.");
    } finally {
      setJoining(false);
    }
  }

  return (
    <JoinTableDialog
      table={table}
      formatName={formatName}
      packs={packsQuery.data ?? []}
      coinBalance={coinBalance}
      joining={joining}
      onClose={onClose}
      onConfirm={(target, payload) => void handleConfirm(target, payload)}
    />
  );
}
