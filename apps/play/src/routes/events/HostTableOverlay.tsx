import { Suspense, lazy, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ConfirmationDialog, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";
import { filterFormatsByScope } from "../../data/formats";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import {
  formatPrintingTreatmentTags,
  resolveBackFaceUrl,
} from "../../cosmetics/card-foils";
import { friendlyFailMessage } from "../../lib/friendly-errors";
import { loadWithRetry } from "../route-preload";
import { gameModeErrorMessage } from "./tables-types";

function extractFailMessage(
  res: { status: string; data?: unknown; message?: string },
  fallback: string,
): string {
  if (res.status === "fail") {
    return friendlyFailMessage(res.data, fallback);
  }
  if (
    res.status === "error" &&
    typeof res.message === "string" &&
    res.message.trim()
  ) {
    return res.message;
  }
  return fallback;
}
import type {
  FormatOption,
  HostPrizeAssetOption,
  HostTablePayload,
  LimitedCubeOption,
  LimitedPackOption,
  TableProfileOption,
} from "./HostTableDialog";

const LazyHostTableDialog = lazy(
  loadWithRetry(() =>
    import("./HostTableDialog").then((m) => ({ default: m.HostTableDialog })),
  ),
);

const EMPTY_FORMATS: FormatOption[] = [];
const EMPTY_PROFILES: TableProfileOption[] = [];
const EMPTY_PACKS: LimitedPackOption[] = [];
const EMPTY_HOST_PRIZE_ASSETS: HostPrizeAssetOption[] = [];
const EMPTY_CUBES: LimitedCubeOption[] = [];

export interface HostTableOverlayTarget {
  mode: "collection" | "open";
  initialFormat?: string | null;
  initialPoolId?: string | null;
  initialCubeId?: string | null;
  hostDeckId?: string | null;
}

/**
 * Opens HostTableDialog in-place over the current screen (Decks, Formats, or
 * Cubes) without jumping tabs to `/tables`. Closing stays on the current screen;
 * creating a table navigates straight into `/events/:id`.
 */
export function HostTableOverlay({
  target,
  onClose,
}: {
  target: HostTableOverlayTarget | null;
  onClose: () => void;
}): ReactElement | null {
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { state, services } = useAccount();
  const { data: accountSummary } = useAccountSummary();
  const [submitting, setSubmitting] = useState(false);

  const owner =
    state.status === "ready" &&
    state.session.state !== "needs_registration" &&
    state.session.accountId
      ? state.session
      : null;
  const open = target !== null;
  const mode = target?.mode ?? "collection";
  const canQueryLive = Boolean(open && owner && services);

  const formatsQuery = useQuery({
    queryKey: ["table-formats", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.formats(token, null, signal);
      if (res.status !== "success") {
        throw new Error("Couldn’t load formats.");
      }
      return filterFormatsByScope(res.data.items, "constructed").map((f) => ({
        id: f.id,
        name: f.name,
      }));
    },
  });

  const profilesQuery = useQuery({
    queryKey: ["table-profiles", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !owner.accountId) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.tableProfiles(
        token,
        owner.accountId,
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Couldn’t load game modes.");
      }
      return res.data.items.map((p): TableProfileOption => {
        const parsedMin = Number(p.minimumSeats);
        const parsedMax = Number(p.seatCapacity);
        return {
          id: p.id,
          key: p.key,
          minSeats: Number.isFinite(parsedMin) ? parsedMin : 0,
          maxSeats: Number.isFinite(parsedMax) ? parsedMax : 0,
          hasMatchmaking: p.hasMatchmaking,
        };
      });
    },
  });

  const supplyPacksQuery = useQuery({
    queryKey: ["host-table-packs", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) {
        return {
          packs: [] as LimitedPackOption[],
          hostAssets: [] as HostPrizeAssetOption[],
        };
      }
      const token = await ownerBearer(services, owner);
      const [shopRes, invRes] = await Promise.all([
        services.api.supplyShop(token, undefined, signal),
        services.api.inventory(token, null, signal),
      ]);
      if (shopRes.status !== "success") {
        throw new Error("Couldn’t load Supply packs.");
      }
      const ownedByProductId = new Map<string, number>();
      const hostAssets: HostPrizeAssetOption[] = [];
      const cardAssetItems: Array<{
        assetDefinitionId: string;
        printingId: string;
        availableQuantity: number;
      }> = [];
      if (invRes.status === "success") {
        for (const item of invRes.data.items) {
          const avail = Number(item.available) || 0;
          if (avail <= 0) continue;
          if (item.asset.kind === "sealed_product") {
            ownedByProductId.set(item.asset.sealedProductId, avail);
            hostAssets.push({
              assetDefinitionId: item.assetId,
              label: item.asset.title ?? "",
              availableQuantity: avail,
              setCode: item.asset.setCode ?? null,
              assetKind: "sealed_product",
            });
          } else if (item.asset.kind === "card") {
            cardAssetItems.push({
              assetDefinitionId: item.assetId,
              printingId: item.asset.printingId,
              availableQuantity: avail,
            });
          }
        }
      }
      if (cardAssetItems.length > 0) {
        const printingIds = Array.from(
          new Set(cardAssetItems.map((c) => c.printingId)),
        ).slice(0, 120);
        const catRes = await services.api.catalogue(
          token,
          { definitionIds: [], printingIds },
          signal,
        );
        if (catRes.status === "success") {
          const defIds = Array.from(
            new Set(catRes.data.printings.map((p) => p.definitionId)),
          );
          const defRes =
            defIds.length > 0
              ? await services.api.catalogue(
                  token,
                  { definitionIds: defIds, printingIds: [] },
                  signal,
                )
              : null;
          const defNameById = new Map<string, string>();
          const defTypeLineById = new Map<string, string>();
          if (defRes?.status === "success") {
            for (const d of defRes.data.cards) {
              defNameById.set(d.id, d.name);
              if (d.typeLine) defTypeLineById.set(d.id, d.typeLine);
            }
          }
          const printingById = new Map(
            catRes.data.printings.map((p) => [p.id, p]),
          );
          for (const c of cardAssetItems) {
            const p = printingById.get(c.printingId);
            if (!p) continue;
            const name = defNameById.get(p.definitionId);
            if (!name) continue;
            const setCode = p.set.code?.toUpperCase() ?? null;
            const treatmentTags = formatPrintingTreatmentTags({
              finish: p.finish,
              promoTypes: p.promoTypes ?? null,
              frameEffects: p.frameEffects ?? null,
              borderColor: p.borderColor ?? null,
              fullArt: p.fullArt ?? null,
            });
            const faceUrl = p.externalPrintingRef
              ? scryfallImage(p.externalPrintingRef, "normal")
              : null;
            const backUrl = resolveBackFaceUrl({
              backImageRef: p.backImageRef ?? null,
              externalPrintingRef: p.externalPrintingRef ?? null,
              layout: p.layout ?? null,
              imageUrl: faceUrl,
            });
            hostAssets.push({
              assetDefinitionId: c.assetDefinitionId,
              label: name,
              ...(treatmentTags.length > 0 ? { treatmentTags } : {}),
              availableQuantity: c.availableQuantity,
              setCode,
              assetKind: "card",
              faceUrl,
              backUrl,
              finish: p.finish,
              collectorNumber: p.collectorNumber ?? null,
              layout: p.layout ?? null,
              typeLine: defTypeLineById.get(p.definitionId) ?? null,
              promoTypes: p.promoTypes ?? null,
              frameEffects: p.frameEffects ?? null,
              borderColor: p.borderColor ?? null,
              fullArt: Boolean(p.fullArt),
              squareCorners: Boolean(p.squareCorners),
            });
          }
        }
      }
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
          const entryEligibility: LimitedPackOption["entryEligibility"] =
            isBoosterPack
              ? "draft_and_sealed"
              : isSixPackSealedKit
                ? "sealed_only"
                : "prize_only";
          const unitCoins =
            Number(prod.unitQuoteCoins ?? prod.basePriceCoins) || 0;
          items.push({
            id: prod.id,
            poolId: pool.poolId,
            setCode: pool.setCode,
            setName: pool.setName ?? null,
            title: prod.title,
            unitCoins,
            availableQuantity: prod.availableQuantity,
            ownedQuantity: ownedByProductId.get(prod.id) ?? 0,
            packEquivalent: isSixPackSealedKit ? 6 : 1,
            entryEligibility,
          });
        }
      }
      return {
        packs: items.sort((a, b) => a.title.localeCompare(b.title)),
        hostAssets: hostAssets.sort((a, b) => a.label.localeCompare(b.label)),
      };
    },
  });

  const cubesQuery = useQuery({
    queryKey: ["host-table-cubes", mode, owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 30_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listCubes(token, mode, signal);
      if (res.status !== "success") return [];
      return res.data.cubes
        .filter((c) => Boolean(c.currentRevisionId))
        .map((c): LimitedCubeOption => ({
          id: c.id,
          revisionId: c.currentRevisionId ?? "",
          name: c.name,
          cardCount: c.cardCount,
          isCommanderCube: c.isCommanderCube,
          faceArtUrl: c.faceArtUrl
            ? (toArtCropUrl(c.faceArtUrl) ?? c.faceArtUrl)
            : null,
        }));
    },
  });

  if (!target) return null;

  const formatOptions: FormatOption[] = formatsQuery.data ?? EMPTY_FORMATS;
  const resolvedProfiles: TableProfileOption[] =
    profilesQuery.data ?? EMPTY_PROFILES;
  const resolvedPacks: LimitedPackOption[] =
    supplyPacksQuery.data?.packs ?? EMPTY_PACKS;
  const resolvedHostPrizeAssets: HostPrizeAssetOption[] =
    supplyPacksQuery.data?.hostAssets ?? EMPTY_HOST_PRIZE_ASSETS;
  const resolvedCubes: LimitedCubeOption[] = cubesQuery.data ?? EMPTY_CUBES;

  const missingFormats = formatOptions.length === 0;
  const missingProfiles = resolvedProfiles.length === 0;
  const loadingOptions = formatsQuery.isFetching || profilesQuery.isFetching;
  const tradeRestricted = accountSummary?.tradeRestricted === true;

  async function handleCreateTable(payload: HostTablePayload) {
    if (!target) return;
    if (!owner || !services) {
      toast.error("Sign in to create a table.");
      return;
    }
    const hostDeckId = target.hostDeckId ?? null;
    setSubmitting(true);
    const lobbyModule = import("./TableLobbyView").catch(() => null);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.createEventLobby(token, {
        playMode: payload.playMode,
        title: payload.title,
        cardSource: payload.cardSource,
        tournamentStructure: payload.tournamentStructure,
        tableProfileRevisionId: payload.tableProfileRevisionId,
        ...(payload.formatId ? { formatId: payload.formatId } : {}),
        ...(payload.cardPoolId ? { cardPoolId: payload.cardPoolId } : {}),
        ...(payload.commanderBracket !== undefined
          ? { commanderBracket: payload.commanderBracket }
          : {}),
        ...(payload.cubeRevisionId
          ? { cubeRevisionId: payload.cubeRevisionId }
          : {}),
        ...(payload.limitedOwnership
          ? { limitedOwnership: payload.limitedOwnership }
          : {}),
        ...(payload.packFundingMode
          ? { packFundingMode: payload.packFundingMode }
          : {}),
        ...(payload.requiredSealedProductId
          ? { requiredSealedProductId: payload.requiredSealedProductId }
          : {}),
        ...(payload.requiredProductQty !== undefined
          ? { requiredProductQty: payload.requiredProductQty }
          : {}),
        ...(payload.hostOwnedPacksToUse !== undefined
          ? { hostOwnedPacksToUse: payload.hostOwnedPacksToUse }
          : {}),
        ...(payload.poolId ? { poolId: payload.poolId } : {}),
        ...(payload.entryProductUnitCoins !== undefined
          ? { entryProductUnitCoins: payload.entryProductUnitCoins }
          : {}),
        ...(payload.packMix ? { packMix: payload.packMix } : {}),
        ...(payload.packMixLabel ? { packMixLabel: payload.packMixLabel } : {}),
        ...(payload.prizeSlots && payload.prizeSlots.length > 0
          ? { prizeSlots: payload.prizeSlots }
          : {}),
        targetSeats: payload.targetSeats,
        totalRounds: payload.totalRounds,
        visibility: payload.visibility,
        allowAiBots: payload.allowAiBots,
        hostIsSpectator: payload.hostIsSpectator,
        planechaseEnabled: payload.planechaseEnabled,
        conspiracyEnabled: payload.conspiracyEnabled,
        ...(payload.rangeOfInfluence !== undefined
          ? { rangeOfInfluence: payload.rangeOfInfluence }
          : {}),
        hostExtraFeeCoins: payload.hostExtraFeeCoins,
      });
      if (res.status === "success") {
        const created = res.data.eventId;
        onClose();
        await Promise.allSettled([
          lobbyModule,
          queryClient.prefetchQuery({
            queryKey: ["event-detail", created, owner.accountId],
            retry: false,
            queryFn: async ({ signal }) => {
              const detail = await services.api.readEventDetail(
                token,
                created,
                signal,
              );
              if (detail.status !== "success") {
                throw new Error("Couldn’t load this table.");
              }
              return detail.data;
            },
          }),
        ]);
        void queryClient.invalidateQueries({ queryKey: ["tables-directory"] });
        void queryClient.invalidateQueries({ queryKey: ["my-active-session"] });
        await navigate(`/events/${created}`, { state: { hostDeckId } });
      } else {
        if (res.status === "error") {
          const active = await services.api
            .readMyActiveSession(token)
            .catch(() => null);
          const recoveredId =
            active?.status === "success"
              ? active.data.activeSyncEvent?.eventId
              : null;
          if (recoveredId) {
            onClose();
            void queryClient.invalidateQueries({
              queryKey: ["tables-directory"],
            });
            void queryClient.invalidateQueries({
              queryKey: ["my-active-session"],
            });
            await navigate(`/events/${recoveredId}`, {
              state: { hostDeckId },
            });
            return;
          }
        }
        toast.error(
          gameModeErrorMessage(
            extractFailMessage(res, "Could not create table."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t create the table. Try again.");
    } finally {
      setSubmitting(false);
    }
  }

  if (missingFormats || missingProfiles) {
    return (
      <ConfirmationDialog
        open
        title="Create table"
        description={
          loadingOptions
            ? "Loading formats and game modes…"
            : "Couldn’t load the available formats and game modes."
        }
        cancelLabel="Cancel"
        confirmLabel="Retry"
        pending={loadingOptions}
        onCancel={onClose}
        onConfirm={() => {
          if (missingFormats) void formatsQuery.refetch();
          if (missingProfiles) void profilesQuery.refetch();
        }}
      />
    );
  }

  return (
    <Suspense fallback={null}>
      <LazyHostTableDialog
        open
        mode={target.mode}
        profiles={resolvedProfiles}
        formats={formatOptions}
        initialFormat={target.initialFormat ?? null}
        initialPoolId={
          target.mode === "open" ? (target.initialPoolId ?? null) : null
        }
        initialCubeId={target.initialCubeId ?? null}
        packs={resolvedPacks}
        supplyLoading={!supplyPacksQuery.data && supplyPacksQuery.isFetching}
        retrySupply={
          !supplyPacksQuery.data && supplyPacksQuery.isError
            ? () => void supplyPacksQuery.refetch()
            : undefined
        }
        cubes={resolvedCubes}
        hostPrizeAssets={resolvedHostPrizeAssets}
        tradeRestricted={tradeRestricted}
        submitting={submitting}
        onClose={onClose}
        onCreate={(payload) => void handleCreateTable(payload)}
      />
    </Suspense>
  );
}
