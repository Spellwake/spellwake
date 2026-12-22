import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  isUnlimitedBasicLandPrinting,
  type CardMetadata,
  type EconomyCommand,
} from "@spellwake/application-contracts";
import { scryfallImage } from "../data/scryfall-images";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../data/account";
import {
  formatDisplayNameFromSlug,
  parseCardCharacteristics,
} from "../data/card-metadata-adapter";
import { useEconomyCommand } from "../data/economy-commands";
import type { EconomyJournal } from "../data/economy-recovery";
import { useMarketListings, usePackProducts } from "../data/economy-queries";
import { friendlyErrorMessage, friendlyFailMessage } from "../lib/friendly-errors";
import { useAllSets } from "./connected-supply";
import { formatPrintingTreatment } from "../cosmetics/card-foils";
import { CONSTRUCTED_FORMAT_NAMES, isConstructedFormat } from "../data/formats";
import { RARITIES, type Rarity } from "../collection/card-sources";
import {
  usePageCardMetadata,
  usePageLabels,
} from "../collection/connected-cards";
import {
  useInventoryGap,
  useWholeInventory,
} from "../collection/connected-inventory";
import {
  MAX_MARKET_BUY_QTY,
  type BuyOrder,
  type Completed,
  type ListableAsset,
  type Listing,
  type ListingItem,
  type ListingsSource,
  type Operation,
  type OperationStage,
} from "./listing-sources";

const LOAD_FAILED = "Couldn’t load listings.";
const UNAVAILABLE = "Listing no longer available.";
const ACCOUNT_LIMIT = "This purchase exceeds your account limit.";
const NO_COINS = "Insufficient balance.";
const NOT_ENOUGH = "Not enough available to list.";
const MARKET_CLOSED = "The market is unavailable for this account.";

const rarityOf = (rarity: string): Rarity | null =>
  (RARITIES as readonly string[]).includes(rarity) ? (rarity as Rarity) : null;
/** A wire amount as a number, or null when it is too large to show exactly. */
const exact = (amount: string): number | null => {
  const value = Number(amount);
  return Number.isSafeInteger(value) ? value : null;
};

type Kind = "listing_buy" | "listing_create" | "listing_cancel";
type Pending = { kind: Kind; targetId: string; operation: Operation };

/** The safe reason a known rejection is shown with. */
function rejection(journal: EconomyJournal, kind: Kind): string {
  if (journal.state !== "rejected") return UNAVAILABLE;
  const errors = journal.errors as Record<string, unknown>;
  if ("restriction" in errors) {
    return friendlyFailMessage(
      errors,
      kind === "listing_create"
        ? "Trade restricted: couldn’t create listing."
        : ACCOUNT_LIMIT,
    );
  }
  if ("coins" in errors) return NO_COINS;
  if ("value" in errors) return ACCOUNT_LIMIT;
  if ("account" in errors) return MARKET_CLOSED;
  if ("assets" in errors && kind === "listing_create") return NOT_ENOUGH;
  const fallback =
    kind === "listing_create" ? "Couldn’t create listing." : UNAVAILABLE;
  return friendlyFailMessage(errors, fallback);
}

/** Commands of this account whose answer never came, as saved by their journals. Reading sends nothing. */
function unresolvedListingCommands(
  origin: string,
  accountId: string,
): EconomyCommand[] {
  const prefix = `spellwake.economy-command.v1:${origin}:${accountId}:listing_`;
  const found: EconomyCommand[] = [];
  try {
    for (let index = 0; index < window.localStorage.length; index += 1) {
      const key = window.localStorage.key(index);
      if (!key?.startsWith(prefix)) continue;
      const value = JSON.parse(window.localStorage.getItem(key) ?? "null") as {
        state?: string;
        command?: { intent?: EconomyCommand };
      } | null;
      if (value?.state === "unresolved" && value.command?.intent)
        found.push(value.command.intent);
    }
  } catch {
    // Unreadable storage restores nothing; the journal still guards any new send.
  }
  return found;
}

/** Every page of one listings read. */
function useAllListings(owned: boolean) {
  const read = useMarketListings(owned ? { owned: true } : {});
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } =
    read;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  return read;
}

/**
 * The account's Listings. Public listings and your own are read in full, so
 * search, filters and sorts apply to every listing; the service has no
 * listing time, so Newest is not offered. The catalogue names each card's
 * printing, finish and rarity and no more, so only Set, Rarity, Finish and
 * price filter cards. Your own are your active listings only. Buying,
 * creating and cancelling each send one journaled economy command; an
 * unknown outcome keeps its dialog and terms, and Check status asks about
 * that same attempt. A reload restores it without sending anything.
 */
export function useConnectedListings(): ListingsSource {
  const gap = useInventoryGap();
  const queries = useQueryClient();
  const { state, services } = useAccount();
  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const summary = useAccountSummary();
  const publicRead = useAllListings(false);
  const ownRead = useAllListings(true);
  const buyOrdersRead = useQuery({
    queryKey: ["market-buy-orders", session?.accountId ?? null],
    enabled: Boolean(session && services),
    queryFn: async ({ signal }) => {
      if (!session || !services) return [];
      const bearer = await ownerBearer(services, session);
      const res = await services.api.listBuyOrders(bearer, signal);
      return res.status === "success" ? res.data.items : [];
    },
    staleTime: 15_000,
    refetchOnWindowFocus: true,
    retry: false,
  });
  const inventory = useWholeInventory();
  const sets = useAllSets();
  const products = usePackProducts();
  // Every product page is read, so each pack has its name.
  const {
    hasNextPage: moreProducts,
    isFetchingNextPage: fetchingProducts,
    isFetchNextPageError: productsError,
    fetchNextPage: fetchProducts,
  } = products;
  useEffect(() => {
    if (moreProducts && !fetchingProducts && !productsError) {
      void fetchProducts();
    }
  }, [moreProducts, fetchingProducts, productsError, fetchProducts]);

  const records = useMemo(() => {
    const byId = new Map<
      string,
      NonNullable<typeof publicRead.data>["pages"][number]["items"][number]
    >();
    for (const read of [publicRead.data, ownRead.data])
      for (const page of read?.pages ?? [])
        for (const item of page.items)
          if (item.state === "listed") byId.set(item.id, item);
    return [...byId.values()];
  }, [publicRead.data, ownRead.data]);

  const ownHistoryRecords = useMemo(() => {
    const byId = new Map<string, (typeof records)[number]>();
    for (const page of ownRead.data?.pages ?? [])
      for (const item of page.items)
        if (item.isOwnListing && (item.state === "sold" || item.state === "canceled"))
          byId.set(item.id, item);
    return [...byId.values()];
  }, [ownRead.data]);

  // Split primary listing labels from background buy-order & whole-inventory labels
  // so browsing Market Listings never blocks on owned-card labels and late buy-order
  // arrivals can never bounce the mounted grid back to a loading skeleton.
  const listingPrintingIds = useMemo(() => {
    const ids = new Set<string>();
    for (const record of records)
      if (record.asset.kind === "card") ids.add(record.asset.printingId);
    for (const record of ownHistoryRecords)
      if (record.asset.kind === "card") ids.add(record.asset.printingId);
    return ids;
  }, [records, ownHistoryRecords]);

  const listingPrintingPages = useMemo(() => {
    const all = [...listingPrintingIds].sort();
    const pages: string[][] = [];
    for (let at = 0; at < all.length; at += 100)
      pages.push(all.slice(at, at + 100));
    return pages;
  }, [listingPrintingIds]);

  const secondaryPrintingPages = useMemo(() => {
    const ids = new Set<string>();
    for (const order of buyOrdersRead.data ?? [])
      if (order.asset.kind === "card" && !listingPrintingIds.has(order.asset.printingId))
        ids.add(order.asset.printingId);
    for (const items of inventory.pages)
      for (const item of items)
        if (item.asset.kind === "card" && !listingPrintingIds.has(item.asset.printingId))
          ids.add(item.asset.printingId);
    const all = [...ids].sort();
    const pages: string[][] = [];
    for (let at = 0; at < all.length; at += 100)
      pages.push(all.slice(at, at + 100));
    return pages;
  }, [buyOrdersRead.data, inventory.pages, listingPrintingIds]);

  const listingLabels = usePageLabels(listingPrintingPages);
  const secondaryLabels = usePageLabels(secondaryPrintingPages);
  const listingMetadataList = usePageCardMetadata(listingPrintingPages);
  const metadataIndex = useMemo(() => {
    const byDef = new Map<string, CardMetadata>();
    const byPrinting = new Map<string, CardMetadata>();
    for (const meta of listingMetadataList) {
      byDef.set(meta.definitionId, meta);
      byPrinting.set(meta.printingId, meta);
    }
    return { byDef, byPrinting };
  }, [listingMetadataList]);
  const named = useMemo(() => {
    const cards = new Map<
      string,
      NonNullable<(typeof listingLabels.pages)[number]>["cards"][number]
    >();
    const printings = new Map<
      string,
      NonNullable<(typeof listingLabels.pages)[number]>["printings"][number]
    >();
    for (const page of [...listingLabels.pages, ...secondaryLabels.pages]) {
      for (const card of page?.cards ?? []) cards.set(card.id, card);
      for (const printing of page?.printings ?? [])
        printings.set(printing.id, printing);
    }
    return { cards, printings };
  }, [listingLabels.pages, secondaryLabels.pages]);
  const setLookup = useMemo(() => {
    const byId = new Map<
      string,
      { code: string | null; keyArtUrl: string | null }
    >();
    const byName = new Map<
      string,
      { code: string | null; keyArtUrl: string | null }
    >();
    const byCode = new Map<
      string,
      { name: string; code: string | null; keyArtUrl: string | null }
    >();
    for (const page of sets.data?.pages ?? []) {
      for (const entry of page.items) {
        const meta = {
          code: entry.code ?? null,
          keyArtUrl: entry.keyArtUrl ?? null,
        };
        byId.set(entry.id, meta);
        byName.set(entry.name.toLowerCase(), meta);
        if (entry.code) {
          byCode.set(entry.code.toUpperCase(), { name: entry.name, ...meta });
        }
      }
    }
    return { byId, byName, byCode };
  }, [sets.data]);

  const packNames = useMemo(
    () =>
      new Map(
        (products.data?.pages ?? []).flatMap((page) =>
          page.items.map((product) => [product.id, product] as const),
        ),
      ),
    [products.data],
  );

  /** A listed or owned asset as people read it, or null until its name is known. */
  const itemOf = useCallback(
    (
      asset:
        | { kind: "card"; printingId: string }
        | { kind: "pack"; recipeId: string }
        | {
            kind: "sealed_product";
            sealedProductId: string;
            title?: string | undefined;
            setCode?: string | null | undefined;
            productLine?: string | undefined;
            physicalModelKind?: string | undefined;
          }
        | { kind: "coin"; currencyKey: string },
    ): ListingItem | null => {
      if (asset.kind === "coin") return null;
      if (asset.kind === "sealed_product") {
        if (!asset.title) return null;
        const code = asset.setCode?.toUpperCase() ?? null;
        const setMeta = code ? setLookup.byCode.get(code) : undefined;
        return {
          kind: "pack",
          product: asset.title,
          setName: setMeta?.name ?? code ?? "",
          setCode: code ?? setMeta?.code ?? null,
          keyArtUrl: setMeta?.keyArtUrl ?? null,
        };
      }
      if (asset.kind === "pack") {
        const product = packNames.get(asset.recipeId);
        if (!product) return null;
        const setMeta =
          setLookup.byId.get(product.setId) ??
          setLookup.byName.get(product.setName.toLowerCase());
        return {
          kind: "pack",
          product: product.name,
          setName: product.setName,
          setCode: product.setCode ?? setMeta?.code ?? null,
          keyArtUrl: product.keyArtUrl ?? setMeta?.keyArtUrl ?? null,
        };
      }
      const printing = named.printings.get(asset.printingId);
      const cardMeta = printing
        ? named.cards.get(printing.definitionId)
        : undefined;
      if (!printing || !cardMeta) return null;
      const isRawNonfoil =
        printing.finish.trim().toLowerCase() === "nonfoil" ||
        printing.finish.trim().toLowerCase() === "non-foil";
      const promoTypes =
        !isRawNonfoil && printing.promoTypes && printing.promoTypes.length > 0
          ? printing.promoTypes
          : null;
      const richMeta =
        metadataIndex.byPrinting.get(printing.id) ??
        metadataIndex.byDef.get(printing.definitionId);
      const parsed = richMeta ? parseCardCharacteristics(richMeta) : null;
      let legality: Record<string, string> | null = cardMeta.legalities ?? null;
      if (richMeta && Object.keys(richMeta.legalities).length > 0) {
        legality = { ...(legality ?? {}) };
        for (const [k, v] of Object.entries(richMeta.legalities)) {
          const display = formatDisplayNameFromSlug(k);
          legality[display.toLowerCase()] = v.toLowerCase();
          legality[k.toLowerCase()] = v.toLowerCase();
        }
      }
      const flavorName =
        printing.flavorName ??
        metadataIndex.byPrinting.get(printing.id)?.flavorName ??
        null;
      return {
        kind: "card",
        cardId: printing.definitionId,
        name: cardMeta.name,
        ...(flavorName ? { flavorName } : {}),
        setCode: printing.set.code?.toUpperCase() ?? null,
        setName: printing.set.name,
        number: printing.collectorNumber,
        finish: formatPrintingTreatment({
          finish: printing.finish,
          promoTypes,
          frameEffects: printing.frameEffects ?? null,
          borderColor: printing.borderColor ?? null,
        }),
        layout: printing.layout ?? richMeta?.layout ?? null,
        ...(promoTypes ? { promoTypes } : {}),
        rarity: rarityOf(printing.rarity),
        faceUrl:
          richMeta?.imageUrl ??
          scryfallImage(printing.externalPrintingRef, "normal"),
        artUrl: scryfallImage(printing.externalPrintingRef, "art_crop"),
        type: cardMeta.typeLine ?? parsed?.typeLine ?? null,
        rules: parsed?.rulesText ?? null,
        manaValue: cardMeta.manaValue ?? parsed?.manaValue ?? null,
        colors: cardMeta.colors ?? parsed?.colors ?? null,
        identity: cardMeta.colorIdentity ?? parsed?.colorIdentity ?? null,
        legality,
        ...(printing.isUniversesBeyond != null
          ? { isUniversesBeyond: printing.isUniversesBeyond }
          : {}),
      };
    },
    [named, metadataIndex, packNames, setLookup],
  );

  const accountId = session?.accountId ?? null;
  const listings = useMemo(
    () =>
      records.flatMap((record): Listing[] => {
        const item = itemOf(record.asset);
        const quantity = exact(record.quantity);
        if (!item || quantity === null) return [];
        return [
          {
            id: record.id,
            assetId: record.assetId,
            revision: record.revision,
            item,
            quantity,
            total: exact(record.totalPrice),
            totalText: record.totalPrice,
            seller: {
              id:
                record.seller?.id ??
                (record.isOwnListing ? (accountId ?? "self") : "anonymous"),
              name: record.isOwnListing
                ? "You"
                : (record.seller?.username ?? "Marketplace seller"),
            },
            isMine: record.isOwnListing,
            listedAt: null,
            state: "listed",
          },
        ];
      }),
    [records, itemOf, accountId],
  );
  const myListingHistory = useMemo<readonly Listing[]>(
    () =>
      ownHistoryRecords.flatMap((record): Listing[] => {
        const item = itemOf(record.asset);
        const quantity = exact(record.quantity);
        if (!item || quantity === null || quantity < 1) return [];
        return [
          {
            id: record.id,
            assetId: record.assetId,
            revision: record.revision,
            item,
            quantity,
            total: exact(record.totalPrice),
            totalText: record.totalPrice,
            seller: {
              id: record.seller?.id ?? accountId ?? "self",
              name: "You",
            },
            isMine: true,
            listedAt: null,
            state: record.state === "sold" ? "sold" : "canceled",
          },
        ];
      }),
    [ownHistoryRecords, itemOf, accountId],
  );
  const buyOrders = useMemo<readonly BuyOrder[]>(
    () =>
      (buyOrdersRead.data ?? []).flatMap((order): BuyOrder[] => {
        if (order.state !== "open") return [];
        const item = itemOf(order.asset);
        const remaining = exact(order.remainingQuantity);
        const unitPrice = exact(order.unitPriceCoins);
        if (!item || remaining === null || remaining < 1 || unitPrice === null) {
          return [];
        }
        const parsedCreated = order.createdAt
          ? Date.parse(order.createdAt)
          : Number.NaN;
        return [
          {
            id: order.id,
            assetId: order.assetId,
            item,
            quantity: remaining,
            unitPriceCoins: unitPrice,
            totalCoins: remaining * unitPrice,
            isMine: order.isMine,
            createdAt: Number.isFinite(parsedCreated) ? parsedCreated : null,
            state: "open",
          },
        ];
      }),
    [buyOrdersRead.data, itemOf],
  );
  const myBuyOrderHistory = useMemo<readonly BuyOrder[]>(
    () =>
      (buyOrdersRead.data ?? []).flatMap((order): BuyOrder[] => {
        if (
          !order.isMine ||
          (order.state !== "filled" && order.state !== "cancelled")
        ) {
          return [];
        }
        const item = itemOf(order.asset);
        const qty = exact(order.quantity);
        const unitPrice = exact(order.unitPriceCoins);
        if (!item || qty === null || qty < 1 || unitPrice === null) {
          return [];
        }
        const parsedCreated = order.createdAt
          ? Date.parse(order.createdAt)
          : Number.NaN;
        return [
          {
            id: order.id,
            assetId: order.assetId,
            item,
            quantity: qty,
            unitPriceCoins: unitPrice,
            totalCoins: qty * unitPrice,
            isMine: true,
            createdAt: Number.isFinite(parsedCreated) ? parsedCreated : null,
            state: order.state,
          },
        ];
      }),
    [buyOrdersRead.data, itemOf],
  );
  const catalogPacks = useMemo(
    () =>
      (products.data?.pages ?? []).flatMap((page) =>
        page.items.flatMap((product) => {
          const item = itemOf({ kind: "pack", recipeId: product.id });
          if (!item) return [];
          return [{ assetId: product.productId, item }];
        }),
      ),
    [products.data, itemOf],
  );
  const productsLoading =
    products.isPending ||
    (products.hasNextPage && !products.isFetchNextPageError);
  const setsLoading =
    sets.isPending || (sets.hasNextPage && !sets.isFetchNextPageError);
  const hasOwnedPacks = useMemo(
    () =>
      inventory.pages.some((items) =>
        items.some(
          (entry) =>
            entry.asset.kind === "pack" ||
            entry.asset.kind === "sealed_product",
        ),
      ),
    [inventory.pages],
  );
  const assets = useMemo((): ListableAsset[] | null => {
    if (
      inventory.isPending ||
      secondaryLabels.isPending ||
      (hasOwnedPacks && (productsLoading || setsLoading))
    ) {
      return null;
    }
    return inventory.pages.flatMap((items) =>
      items.flatMap((entry): ListableAsset[] => {
        const item = itemOf(entry.asset);
        const available = exact(entry.available);
        if (!item || available === null || available < 1) return [];
        if (item.kind === "card") {
          const rawFinish =
            entry.asset.kind === "card"
              ? (named.printings.get(entry.asset.printingId)?.finish ??
                item.finish)
              : item.finish;
          if (
            isUnlimitedBasicLandPrinting({
              setCode: item.setCode,
              collectorNumber: item.number,
              finish: rawFinish,
            })
          ) {
            return [];
          }
        }
        return [{ id: entry.assetId, item, available }];
      }),
    );
  }, [
    inventory.pages,
    inventory.isPending,
    secondaryLabels.isPending,
    hasOwnedPacks,
    productsLoading,
    setsLoading,
    itemOf,
    named.printings,
  ]);

  // One command at a time, held open until its outcome is known.
  const [pending, setPending] = useState<Pending | null>(null);
  const [wantsSubmit, setWantsSubmit] = useState<EconomyCommand | null>(null);
  const [completed, setCompleted] = useState<Completed | null>(null);
  const [isFailureDismissed, setIsFailureDismissed] = useState(false);
  const command = useEconomyCommand(
    pending ? { kind: pending.kind, targetId: pending.targetId } : null,
  );
  const { journal, run } = command;

  const withStage = (current: Pending, stage: OperationStage): Pending => ({
    ...current,
    operation: { ...current.operation, stage },
  });
  const settle = useCallback((result: EconomyJournal | null) => {
    setPending((current) => {
      if (!current) return current;
      if (result?.state === "accepted") {
        const { operation } = current;
        setCompleted(
          operation.kind === "buy"
            ? { kind: "bought", listing: operation.listing }
            : operation.kind === "cancel"
              ? { kind: "cancelled", listingId: operation.listing.id }
              : { kind: "created", listingId: result.ack.resourceId },
        );
        return null;
      }
      if (result?.state === "rejected")
        return withStage(current, {
          kind: "rejected",
          message: rejection(result, current.kind),
        });
      return withStage(current, { kind: "unconfirmed", isChecking: false });
    });
  }, []);

  // The first attempt is sent once its journal is in hand; an earlier unanswered one is settled first.
  useEffect(() => {
    if (!wantsSubmit || !pending) return;
    setWantsSubmit(null);
    if (journal.status === "unavailable")
      return setPending((current) =>
        current
          ? withStage(current, { kind: "rejected", message: MARKET_CLOSED })
          : current,
      );
    const prior = journal.status === "saved" ? journal.value : null;
    if (prior?.state === "unresolved")
      return setPending((current) =>
        current
          ? withStage(current, { kind: "unconfirmed", isChecking: false })
          : current,
      );
    run.mutate(
      { type: "submit", expected: prior, draft: wantsSubmit },
      {
        onSuccess: settle,
        onError: (error) => {
          const message =
            error instanceof Error && error.message.trim()
              ? error.message
              : null;
          if (
            message &&
            message !== "Couldn’t reach the server. Try again."
          ) {
            setPending((current) =>
              current
                ? withStage(current, { kind: "rejected", message })
                : current,
            );
            return;
          }
          settle(null);
        },
      },
    );
  }, [wantsSubmit, pending, journal, run, settle]);

  // A reload restores a command that never got its answer, and sends nothing.
  const origin = services?.api.origin ?? null;
  useEffect(() => {
    if (!origin || !accountId || pending) return;
    for (const intent of unresolvedListingCommands(origin, accountId)) {
      if (intent.kind === "listing_buy" || intent.kind === "listing_cancel") {
        const listing = listings.find(
          (entry) => entry.id === intent.command.listingId,
        );
        if (!listing) continue;
        setPending({
          kind: intent.kind,
          targetId: listing.id,
          operation: {
            kind: intent.kind === "listing_buy" ? "buy" : "cancel",
            listing,
            stage: { kind: "unconfirmed", isChecking: false },
          },
        });
        return;
      }
      if (intent.kind === "listing_create") {
        const asset = (assets ?? []).find(
          (entry) => entry.id === intent.command.lot.assetId,
        );
        const quantity = exact(intent.command.lot.quantity);
        const total = exact(intent.command.totalPrice);
        if (!asset || quantity === null || total === null) continue;
        setPending({
          kind: "listing_create",
          targetId: asset.id,
          operation: {
            kind: "create",
            asset,
            quantity,
            total,
            stage: { kind: "unconfirmed", isChecking: false },
          },
        });
        return;
      }
    }
  }, [origin, accountId, pending, listings, assets]);

  const isBusy =
    pending !== null && pending.operation.stage.kind !== "rejected";
  const start = (next: Pending, draft: EconomyCommand) => {
    if (isBusy) return;
    setPending(next);
    setWantsSubmit(draft);
  };

  const hasPackListings = useMemo(
    () =>
      records.some(
        (record) =>
          record.asset.kind === "pack" ||
          record.asset.kind === "sealed_product",
      ) ||
      ownHistoryRecords.some(
        (record) =>
          record.asset.kind === "pack" ||
          record.asset.kind === "sealed_product",
      ),
    [records, ownHistoryRecords],
  );
  const availableFormats = useMemo(() => {
    const merged = new Set<string>(CONSTRUCTED_FORMAT_NAMES);
    for (const meta of listingMetadataList) {
      for (const key of Object.keys(meta.legalities)) {
        const display = formatDisplayNameFromSlug(key);
        if (isConstructedFormat(display)) merged.add(display);
      }
    }
    return [...merged].sort((a, b) => a.localeCompare(b));
  }, [listingMetadataList]);
  const hydratedAccountRef = useRef<string | null>(null);
  const currentOwnerKey = session?.accountId ?? "__anon__";
  if (gap) {
    hydratedAccountRef.current = null;
    return { status: gap };
  }
  const hasHydrated = hydratedAccountRef.current === currentOwnerKey;
  const publicLoading =
    publicRead.isPending ||
    (publicRead.hasNextPage && !publicRead.isFetchNextPageError);
  const ownLoading =
    ownRead.isPending ||
    (ownRead.hasNextPage && !ownRead.isFetchNextPageError);
  const labelsStillResolving =
    records.length > 0 &&
    listings.length === 0 &&
    (listingLabels.isPending ||
      listingLabels.pages.length < listingPrintingPages.length ||
      listingLabels.pages.some((p) => !p));
  // Hold the loading skeleton during initial hydration (including when returning
  // via Back from Trade Room while listing card labels are still resolving),
  // but never bounce back to loading while an active dialog/command is open.
  if (
    !hasHydrated &&
    pending === null &&
    (publicLoading ||
      ownLoading ||
      listingLabels.isPending ||
      labelsStillResolving ||
      (hasPackListings && (productsLoading || setsLoading)))
  ) {
    return { status: "loading" };
  }
  hydratedAccountRef.current = currentOwnerKey;
  const readFailed =
    (publicRead.isError && !publicRead.data) ||
    (ownRead.isError && !ownRead.data);
  const isUnread = readFailed && listings.length === 0;

  const balance = Number(summary.data?.wallet.available);
  return {
    status: "ready",
    listings,
    facets: {
      formats: availableFormats,
      color: true,
      type: true,
      rarity: true,
      manaValue: true,
      finish: true,
      universesBeyond: true,
      sorts: ["price-asc", "price-desc", "name-asc"],
    },
    isAppending:
      publicRead.hasNextPage ||
      ownRead.hasNextPage ||
      publicRead.isFetchingNextPage,
    isUnread,
    failure:
      (readFailed || listingLabels.isError) && !isFailureDismissed
        ? LOAD_FAILED
        : null,
    dismissFailure: () => setIsFailureDismissed(true),
    balance: Number.isSafeInteger(balance) ? balance : null,
    assets,
    catalogPacks,
    buyOrders,
    myListingHistory,
    myBuyOrderHistory,
    canTrade: session?.state === "active",
    placeBuyOrder: async ({ assetId, quantity, unitPriceCoins }) => {
      if (!session || !services) {
        return { ok: false, message: MARKET_CLOSED };
      }
      try {
        const bearer = await ownerBearer(services, session);
        const scryfallMatch = /^scryfall:([\x21-\x7e]{1,128}):(nonfoil|foil|etched)$/i.exec(
          assetId,
        );
        const payload = scryfallMatch
          ? {
              externalPrintingRef: scryfallMatch[1]!,
              finish: scryfallMatch[2]!.toLowerCase() as
                | "nonfoil"
                | "foil"
                | "etched",
              quantity: String(quantity),
              unitPriceCoins: String(unitPriceCoins),
              requestId: crypto.randomUUID(),
            }
          : {
              assetId,
              quantity: String(quantity),
              unitPriceCoins: String(unitPriceCoins),
              requestId: crypto.randomUUID(),
            };
        const res = await services.api.placeBuyOrder(bearer, payload);
        if (res.status === "success") {
          await Promise.all([
            queries.invalidateQueries({ queryKey: ["market-buy-orders"] }),
            queries.invalidateQueries({ queryKey: ["market-listings"] }),
            queries.invalidateQueries({ queryKey: ["economy-inventory"] }),
            queries.invalidateQueries({ queryKey: ["account-summary"] }),
          ]);
          return { ok: true, orderId: res.data.resourceId };
        }
        const errors =
          res.status === "fail" ? (res.data as Record<string, unknown>) : {};
        const restriction =
          typeof errors.restriction === "string"
            ? friendlyErrorMessage(errors.restriction, "Couldn’t place bid.")
            : null;
        const message =
          restriction ??
          ("asset" in errors
            ? "This printing isn’t in the Spellwake catalogue yet."
            : "coins" in errors
              ? NO_COINS
              : "account" in errors
                ? MARKET_CLOSED
                : "Couldn’t place bid.");
        return { ok: false, message };
      } catch {
        return { ok: false, message: "Couldn’t place bid." };
      }
    },
    cancelBuyOrder: async (orderId) => {
      if (!session || !services) {
        return { ok: false, message: MARKET_CLOSED };
      }
      try {
        const bearer = await ownerBearer(services, session);
        const res = await services.api.cancelBuyOrder(
          bearer,
          orderId,
          crypto.randomUUID(),
        );
        if (res.status === "success") {
          await Promise.all([
            queries.invalidateQueries({ queryKey: ["market-buy-orders"] }),
            queries.invalidateQueries({ queryKey: ["account-summary"] }),
          ]);
          return { ok: true };
        }
        return { ok: false, message: "Couldn’t cancel bid." };
      } catch {
        return { ok: false, message: "Couldn’t cancel bid." };
      }
    },
    fillBuyOrder: async (orderId, quantity) => {
      if (!session || !services) {
        return { ok: false, message: MARKET_CLOSED };
      }
      try {
        const bearer = await ownerBearer(services, session);
        const res = await services.api.fillBuyOrder(bearer, orderId, {
          quantity: String(quantity),
          requestId: crypto.randomUUID(),
        });
        if (res.status === "success") {
          await Promise.all([
            queries.invalidateQueries({ queryKey: ["market-buy-orders"] }),
            queries.invalidateQueries({ queryKey: ["market-listings"] }),
            queries.invalidateQueries({ queryKey: ["economy-inventory"] }),
            queries.invalidateQueries({ queryKey: ["account-summary"] }),
          ]);
          return { ok: true };
        }
        const errors =
          res.status === "fail" ? (res.data as Record<string, unknown>) : {};
        const message =
          "assets" in errors
            ? NOT_ENOUGH
            : "account" in errors
              ? MARKET_CLOSED
              : "Couldn’t sell into bid.";
        return { ok: false, message };
      } catch {
        return { ok: false, message: "Couldn’t sell into bid." };
      }
    },
    operation: pending?.operation ?? null,
    completed,
    dismissCompleted: () => setCompleted(null),
    buy: (listingId) => {
      const listing = listings.find((entry) => entry.id === listingId);
      if (!listing || listing.isMine || listing.total === null) return;
      start(
        {
          kind: "listing_buy",
          targetId: listing.id,
          operation: { kind: "buy", listing, stage: { kind: "pending" } },
        },
        {
          kind: "listing_buy",
          command: {
            requestId: crypto.randomUUID(),
            listingId: listing.id,
            expectedRevision: listing.revision,
            expectedTotal: listing.totalText,
          },
        },
      );
    },
    buyPartial: (listingId, requestedQuantity) => {
      const listing = listings.find((entry) => entry.id === listingId);
      if (
        !listing ||
        listing.isMine ||
        listing.total === null ||
        !session ||
        !services ||
        isBusy
      ) {
        return;
      }
      const qty = Math.max(
        1,
        Math.min(
          MAX_MARKET_BUY_QTY,
          listing.quantity,
          Math.floor(requestedQuantity),
        ),
      );
      if (qty >= listing.quantity) {
        start(
          {
            kind: "listing_buy",
            targetId: listing.id,
            operation: { kind: "buy", listing, stage: { kind: "pending" } },
          },
          {
            kind: "listing_buy",
            command: {
              requestId: crypto.randomUUID(),
              listingId: listing.id,
              expectedRevision: listing.revision,
              expectedTotal: listing.totalText,
            },
          },
        );
        return;
      }
      setPending({
        kind: "listing_buy",
        targetId: listing.id,
        operation: { kind: "buy", listing, stage: { kind: "pending" } },
      });
      void (async () => {
        try {
          const bearer = await ownerBearer(services, session);
          const res = await services.api.buyListingPartial(bearer, listing.id, {
            requestId: crypto.randomUUID(),
            quantity: String(qty),
            expectedRevision: listing.revision,
          });
          if (res.status === "success") {
            setPending(null);
            setCompleted({ kind: "bought", listing, quantity: qty });
            await Promise.all([
              queries.invalidateQueries({ queryKey: ["market-listings"] }),
              queries.invalidateQueries({ queryKey: ["economy-inventory"] }),
              queries.invalidateQueries({ queryKey: ["account-summary"] }),
            ]);
            return;
          }
          if (res.status === "error") {
            setPending((current) =>
              current
                ? withStage(current, {
                    kind: "rejected",
                    message: "Couldn’t complete purchase. Try again.",
                  })
                : null,
            );
            return;
          }
          const errors = res.data as Record<string, unknown>;
          const message =
            "coins" in errors
              ? NO_COINS
              : "value" in errors
                ? ACCOUNT_LIMIT
                : "account" in errors
                  ? MARKET_CLOSED
                  : "revision" in errors || "price" in errors
                    ? "Listing changed. Check the updated terms."
                    : "listing" in errors || "assets" in errors || "quantity" in errors
                      ? UNAVAILABLE
                      : "Couldn’t complete purchase. Try again.";
          setPending((current) =>
            current ? withStage(current, { kind: "rejected", message }) : null,
          );
        } catch {
          setPending((current) =>
            current
              ? withStage(current, {
                  kind: "rejected",
                  message: "Couldn’t complete purchase. Try again.",
                })
              : null,
          );
        }
      })();
    },
    create: (assetId, quantity, total) => {
      const asset = assets?.find((entry) => entry.id === assetId);
      if (!asset) return;
      start(
        {
          kind: "listing_create",
          targetId: asset.id,
          operation: {
            kind: "create",
            asset,
            quantity,
            total,
            stage: { kind: "pending" },
          },
        },
        {
          kind: "listing_create",
          command: {
            requestId: crypto.randomUUID(),
            lot: { assetId: asset.id, quantity: String(quantity) },
            totalPrice: String(total),
          },
        },
      );
    },
    cancel: (listingId) => {
      const listing = listings.find((entry) => entry.id === listingId);
      if (!listing?.isMine) return;
      start(
        {
          kind: "listing_cancel",
          targetId: listing.id,
          operation: { kind: "cancel", listing, stage: { kind: "pending" } },
        },
        {
          kind: "listing_cancel",
          command: { requestId: crypto.randomUUID(), listingId: listing.id },
        },
      );
    },
    checkStatus: () => {
      if (!pending || pending.operation.stage.kind !== "unconfirmed") return;
      if (journal.status !== "saved" || journal.value.state !== "unresolved") {
        settle(journal.status === "saved" ? journal.value : null);
        return;
      }
      setPending(withStage(pending, { kind: "unconfirmed", isChecking: true }));
      run.mutate(
        { type: "recover", expected: journal.value },
        { onSuccess: settle, onError: () => settle(null) },
      );
    },
    dismissOperation: () =>
      setPending((current) => {
        if (!current) return null;
        if (current.operation.stage.kind === "rejected") return null;
        if (
          current.operation.stage.kind === "unconfirmed" &&
          !current.operation.stage.isChecking
        ) {
          if (origin && accountId) {
            try {
              const key = `spellwake.economy-command.v1:${origin}:${accountId}:${current.kind}:${current.targetId}`;
              window.localStorage.removeItem(key);
            } catch {
              // Storage unavailable; still clear in-memory pending dialog.
            }
          }
          void Promise.all([
            queries.invalidateQueries({ queryKey: ["market-listings"] }),
            queries.invalidateQueries({ queryKey: ["economy-inventory"] }),
            queries.invalidateQueries({ queryKey: ["account-summary"] }),
          ]);
          return null;
        }
        return current;
      }),
  };
}
