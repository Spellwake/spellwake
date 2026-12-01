import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  parseAsArrayOf,
  parseAsBoolean,
  parseAsInteger,
  parseAsString,
  parseAsStringLiteral,
  useQueryStates,
} from "nuqs";
import { AnimatePresence, motion } from "motion/react";
import { Plus, SlidersHorizontal } from "@spellwake/ui/icons";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  FeedbackMessages,
  FilterChip,
  SelectMenu,
  TextField,
} from "@spellwake/ui";
import {
  CARD_COLORS,
  COLOR_NAMES,
  RARITIES,
  RARITY_NAMES,
} from "../../collection/card-sources";
import {
  FINISH_LABELS,
  KIND_LABELS,
  listingFilterCount,
  listingName,
  listingSets,
  matchListings,
  nextSelection,
  purchasedMessage,
  SORT_LABELS,
  type BuyOrder,
  type Finish,
  type Listing,
  type ListingKind,
  type ListingQuery,
  type ListingSort,
  type ListingsSource,
} from "../../market/listing-sources";
import { useArrival } from "../../lib/arrival";
import { useDeviceClass, useShellLayout } from "../../lib/display-scale";
import { motionLanguage as m } from "../../lib/motion";
import { FilterPanel } from "../cards/FilterPanel";
import * as cards from "../cards/cards.css";
import { BuyOrderDialog, type BuyOrderTarget } from "./BuyOrderDialog";
import { CreateListingDialog } from "./CreateListingDialog";
import {
  BuyDialog,
  CancelDialog,
  COIN,
  ListingArt,
  SellToBuyOrderDialog,
} from "./ListingDialogs";
import { ListingFilters } from "./ListingFilters";
import * as s from "./market.css";

const KINDS = Object.keys(KIND_LABELS) as ListingKind[];
const FINISHES = Object.keys(FINISH_LABELS) as Finish[];
const SORTS = Object.keys(SORT_LABELS) as ListingSort[];
const GAP_COPY = {
  "signed-out": {
    title: "Sign in to use the market",
    description: "Listings belong to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start trading.",
  },
} as const;

/** Everything Listings is narrowed and ordered by lives in the address, so returning restores it. */
const queryParsers = {
  q: parseAsString.withDefault(""),
  kind: parseAsStringLiteral(KINDS).withDefault("all"),
  mine: parseAsBoolean.withDefault(false),
  sort: parseAsStringLiteral(SORTS),
  format: parseAsString,
  set: parseAsArrayOf(parseAsString).withDefault([]),
  color: parseAsArrayOf(parseAsStringLiteral(CARD_COLORS)).withDefault([]),
  identity: parseAsBoolean.withDefault(false),
  colorless: parseAsBoolean.withDefault(false),
  type: parseAsArrayOf(parseAsString).withDefault([]),
  rarity: parseAsArrayOf(parseAsStringLiteral(RARITIES)).withDefault([]),
  mvmin: parseAsInteger,
  mvmax: parseAsInteger,
  finish: parseAsStringLiteral(FINISHES).withDefault("any"),
  pmin: parseAsInteger,
  pmax: parseAsInteger,
  listing: parseAsString,
};

const isSpecialFinish = (finish: string): boolean =>
  finish.trim().length > 0 && finish.toLowerCase() !== "nonfoil";

const formatQuantity = (kind: "card" | "pack", qty: number): string =>
  kind === "pack"
    ? `${qty} ${qty === 1 ? "pack" : "packs"}`
    : `${qty} ${qty === 1 ? "copy" : "copies"}`;

/**
 * Unified Market screen: clean product grid + frosted Bid/Ask inspector.
 * All product-type, finish, set, color, rarity, and price filters live inside
 * the Filters drawer so the toolbar stays uncluttered as MTG product types scale.
 */
export function ListingsPage({
  source,
}: {
  source: ListingsSource;
}): ReactElement {
  const [params, setParams] = useQueryStates(queryParsers);
  const isCompact = useShellLayout() === "compact";
  const isPhone = useDeviceClass() === "phone";
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [buying, setBuying] = useState<Listing | null>(null);
  const [cancelling, setCancelling] = useState<Listing | null>(null);
  const [sellingOrder, setSellingOrder] = useState<BuyOrder | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [isPlacingOrder, setIsPlacingOrder] = useState(false);
  const [orderNotice, setOrderNotice] = useState<string | null>(null);
  const [buyQty, setBuyQty] = useState(1);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const actionButton = useRef<HTMLButtonElement>(null);
  const returnTarget = useRef<HTMLElement | null>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const buyOrderButton = useRef<HTMLButtonElement>(null);
  const sellOrderButton = useRef<HTMLButtonElement>(null);
  const listHeading = useRef<HTMLHeadingElement>(null);
  const scrollRegion = useRef<HTMLDivElement>(null);

  const ready = source.status === "ready" ? source : null;
  const facets = ready?.facets;
  const sorts = facets?.sorts ?? SORTS;
  const query: ListingQuery = {
    search: params.q,
    kind: params.kind,
    mine: params.mine,
    sort:
      params.sort && sorts.includes(params.sort)
        ? params.sort
        : (sorts[0] ?? "name-asc"),
    format: facets?.formats?.includes(params.format ?? "")
      ? params.format
      : null,
    sets: params.set,
    colorMode: params.identity ? "identity" : "color",
    colors: facets?.color ? params.color : [],
    colorless: facets?.color ? params.colorless : false,
    types: facets?.type ? params.type : [],
    rarities: facets?.rarity ? params.rarity : [],
    manaMin: facets?.manaValue ? params.mvmin : null,
    manaMax: facets?.manaValue ? params.mvmax : null,
    finish: params.finish,
    priceMin: params.pmin,
    priceMax: params.pmax,
  };
  const queryKey = JSON.stringify(query);
  const shown = useMemo(
    () =>
      ready
        ? matchListings(ready.listings, JSON.parse(queryKey) as ListingQuery)
        : [],
    [ready, queryKey],
  );
  const sets = useMemo(
    () => listingSets(ready?.listings ?? [], query.kind),
    [ready, query.kind],
  );
  const selected =
    shown.find((listing) => listing.id === params.listing) ?? shown[0] ?? null;

  const update = useCallback(
    (next: Partial<ListingQuery>) => {
      void setParams({
        ...("search" in next ? { q: next.search || null } : {}),
        ...("kind" in next ? { kind: next.kind ?? null } : {}),
        ...("mine" in next ? { mine: next.mine || null } : {}),
        ...("sort" in next ? { sort: next.sort ?? null } : {}),
        ...("format" in next ? { format: next.format ?? null } : {}),
        ...("sets" in next
          ? { set: next.sets?.length ? [...next.sets] : null }
          : {}),
        ...("colorMode" in next
          ? { identity: next.colorMode === "identity" || null }
          : {}),
        ...("colors" in next
          ? { color: next.colors?.length ? [...next.colors] : null }
          : {}),
        ...("colorless" in next ? { colorless: next.colorless || null } : {}),
        ...("types" in next
          ? { type: next.types?.length ? [...next.types] : null }
          : {}),
        ...("rarities" in next
          ? { rarity: next.rarities?.length ? [...next.rarities] : null }
          : {}),
        ...("manaMin" in next ? { mvmin: next.manaMin ?? null } : {}),
        ...("manaMax" in next ? { mvmax: next.manaMax ?? null } : {}),
        ...("finish" in next
          ? { finish: next.finish === "any" ? null : (next.finish ?? null) }
          : {}),
        ...("priceMin" in next ? { pmin: next.priceMin ?? null } : {}),
        ...("priceMax" in next ? { pmax: next.priceMax ?? null } : {}),
      });
    },
    [setParams],
  );

  const resetFilters = (): void =>
    update({
      kind: "all",
      mine: false,
      format: null,
      sets: [],
      colors: [],
      colorless: false,
      types: [],
      rarities: [],
      manaMin: null,
      manaMax: null,
      finish: "any",
      priceMin: null,
      priceMax: null,
    });

  const select = (id: string | null) =>
    void setParams({ listing: id }, { history: "replace" });

  const lastShown = useRef<readonly Listing[]>([]);
  useEffect(() => {
    if (shown.length > 0) lastShown.current = shown;
  }, [shown]);

  const completed = ready?.completed ?? null;
  const handled = useRef<typeof completed>(null);
  useEffect(() => {
    if (!completed || handled.current === completed) return;
    handled.current = completed;
    if (completed.kind === "bought") {
      setBuying(null);
      const next = nextSelection(lastShown.current, completed.listing.id);
      select(next);
      if (!next) returnTarget.current = listHeading.current;
    } else if (completed.kind === "cancelled") {
      setCancelling(null);
      const next = nextSelection(lastShown.current, completed.listingId);
      select(next);
      if (!next) returnTarget.current = listHeading.current;
    } else {
      setIsCreating(false);
      void setParams({
        ...Object.fromEntries(
          Object.keys(queryParsers).map((key) => [key, null]),
        ),
        sort: params.sort,
        listing: completed.listingId,
      });
    }
  }, [completed, params.sort, setParams]);

  const selectedId = selected?.id ?? null;
  useEffect(() => {
    if (!selectedId) return;
    scrollRegion.current
      ?.querySelector<HTMLElement>(`[data-listing="${CSS.escape(selectedId)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [selectedId]);

  useEffect(() => {
    setBuyQty(1);
  }, [selected?.id]);

  // Index open buy orders by assetId, highest bid first.
  const buyOrdersByAsset = useMemo(() => {
    const map = new Map<string, BuyOrder[]>();
    for (const order of ready?.buyOrders ?? []) {
      const list = map.get(order.assetId) ?? [];
      list.push(order);
      map.set(order.assetId, list);
    }
    for (const list of map.values()) {
      list.sort((a, b) => b.unitPriceCoins - a.unitPriceCoins);
    }
    return map;
  }, [ready?.buyOrders]);

  const operation = ready?.operation ?? null;
  const count =
    listingFilterCount(query) +
    (query.kind !== "all" ? 1 : 0) +
    (query.mine ? 1 : 0);

  const chips: { key: string; label: string; remove: () => void }[] = [
    ...(query.kind !== "all"
      ? [
          {
            key: "kind",
            label: KIND_LABELS[query.kind],
            remove: () => update({ kind: "all" }),
          },
        ]
      : []),
    ...(query.mine
      ? [
          {
            key: "mine",
            label: "My listings",
            remove: () => update({ mine: false }),
          },
        ]
      : []),
    ...query.sets.map((key) => ({
      key: `set-${key}`,
      label: sets.find((set) => set.key === key)?.code ?? key,
      remove: () =>
        update({ sets: query.sets.filter((value) => value !== key) }),
    })),
    ...(query.priceMin !== null || query.priceMax !== null
      ? [
          {
            key: "price",
            label: `${query.priceMin ?? 0}–${query.priceMax ?? "any"} coins`,
            remove: () => update({ priceMin: null, priceMax: null }),
          },
        ]
      : []),
    ...(query.format
      ? [
          {
            key: "format",
            label: query.format,
            remove: () => update({ format: null }),
          },
        ]
      : []),
    ...query.colors.map((color) => ({
      key: `color-${color}`,
      label: COLOR_NAMES[color],
      remove: () =>
        update({ colors: query.colors.filter((c) => c !== color) }),
    })),
    ...(query.colorless
      ? [
          {
            key: "colorless",
            label: "Colorless",
            remove: () => update({ colorless: false }),
          },
        ]
      : []),
    ...query.types.map((type) => ({
      key: `type-${type}`,
      label: type,
      remove: () => update({ types: query.types.filter((t) => t !== type) }),
    })),
    ...query.rarities.map((rarity) => ({
      key: `rarity-${rarity}`,
      label: RARITY_NAMES[rarity],
      remove: () =>
        update({ rarities: query.rarities.filter((r) => r !== rarity) }),
    })),
    ...(query.manaMin !== null || query.manaMax !== null
      ? [
          {
            key: "mana",
            label: `MV ${query.manaMin ?? "0"}–${query.manaMax ?? "any"}`,
            remove: () => update({ manaMin: null, manaMax: null }),
          },
        ]
      : []),
    ...(query.finish !== "any"
      ? [
          {
            key: "finish",
            label: FINISH_LABELS[query.finish],
            remove: () => update({ finish: "any" }),
          },
        ]
      : []),
  ];

  const messages = [
    ...(ready?.failure
      ? [{ id: "read", text: ready.failure, onDismiss: ready.dismissFailure }]
      : []),
    ...(completed && ready
      ? [
          {
            id: "done",
            tone: "success" as const,
            text:
              completed.kind === "bought"
                ? purchasedMessage(completed.listing)
                : completed.kind === "created"
                  ? "Listing created."
                  : "Listing cancelled.",
            onDismiss: ready.dismissCompleted,
          },
        ]
      : []),
    ...(orderNotice
      ? [
          {
            id: "buy-order-done",
            tone: "success" as const,
            text: orderNotice,
            onDismiss: () => setOrderNotice(null),
          },
        ]
      : []),
  ];

  const buyOrderTargets = useMemo<readonly BuyOrderTarget[]>(() => {
    if (!ready) return [];
    const byId = new Map<string, BuyOrderTarget>();
    for (const listing of ready.listings) {
      if (!listing.assetId) continue;
      const unit =
        listing.total !== null && listing.quantity > 0
          ? Math.max(1, Math.round(listing.total / listing.quantity))
          : null;
      const existing = byId.get(listing.assetId);
      if (
        !existing ||
        (unit !== null &&
          (existing.referenceUnitPrice === null ||
            unit < existing.referenceUnitPrice))
      ) {
        byId.set(listing.assetId, {
          assetId: listing.assetId,
          item: listing.item,
          referenceUnitPrice: unit,
        });
      }
    }
    for (const asset of ready.assets ?? []) {
      if (!byId.has(asset.id)) {
        byId.set(asset.id, {
          assetId: asset.id,
          item: asset.item,
          referenceUnitPrice: null,
        });
      }
    }
    return [...byId.values()].sort((a, b) =>
      listingName(a.item).localeCompare(listingName(b.item)),
    );
  }, [ready]);

  const filters =
    ready && facets ? (
      <ListingFilters
        query={query}
        facets={facets}
        sets={sets}
        onChange={update}
      />
    ) : null;

  const canSelectListingQty = (listing: Listing): boolean =>
    !listing.isMine &&
    Boolean(ready?.buyPartial) &&
    listing.quantity > 1 &&
    listing.total !== null &&
    listing.total % listing.quantity === 0;

  const listingUnitPrice = (listing: Listing): number | null => {
    if (listing.total === null || listing.quantity < 1) return null;
    if (listing.quantity === 1) return listing.total;
    return listing.total % listing.quantity === 0
      ? listing.total / listing.quantity
      : null;
  };

  const activeListingQty = selected
    ? canSelectListingQty(selected)
      ? Math.max(1, Math.min(selected.quantity, buyQty))
      : selected.quantity
    : 1;

  const activeListingTotal = selected
    ? selected.total !== null
      ? canSelectListingQty(selected)
        ? (selected.total / selected.quantity) * activeListingQty
        : selected.total
      : null
    : null;

  const selectedOrders = useMemo(() => {
    if (!selected?.assetId) return [];
    return buyOrdersByAsset.get(selected.assetId) ?? [];
  }, [selected?.assetId, buyOrdersByAsset]);

  const topBidByAsset = useMemo(() => {
    const map = new Map<string, number>();
    for (const [assetId, orders] of buyOrdersByAsset.entries()) {
      const top = orders.find((o) => !o.isMine) ?? orders[0];
      if (top) map.set(assetId, top.unitPriceCoins);
    }
    return map;
  }, [buyOrdersByAsset]);

  const lowestAskByAsset = useMemo(() => {
    const map = new Map<string, number>();
    for (const listing of ready?.listings ?? []) {
      if (!listing.assetId || listing.isMine) continue;
      const unit = listingUnitPrice(listing);
      if (unit === null) continue;
      const prev = map.get(listing.assetId);
      if (prev === undefined || unit < prev) map.set(listing.assetId, unit);
    }
    return map;
  }, [ready?.listings]);

  const highestBid = selectedOrders[0] ?? null;
  const bestFillableBid =
    selectedOrders.find((order) => !order.isMine) ?? null;
  const totalBidQuantity = selectedOrders.reduce(
    (sum, order) => sum + order.quantity,
    0,
  );

  const [packTilt, setPackTilt] = useState<{ rx: number; ry: number } | null>(
    null,
  );
  const selectedUnitPrice = selected ? listingUnitPrice(selected) : null;
  const selectedShowPerEach =
    selected !== null && selectedUnitPrice !== null && selected.quantity > 1;

  const inspector = selected ? (
    <div className={s.inspectorBody}>
      <div
        className={s.inspectorArtStage}
        onPointerMove={
          selected.item.kind === "pack"
            ? (event) => {
                const rect = event.currentTarget.getBoundingClientRect();
                const nx =
                  ((event.clientX - rect.left) / Math.max(1, rect.width)) * 2 -
                  1;
                const ny =
                  ((event.clientY - rect.top) / Math.max(1, rect.height)) * 2 -
                  1;
                setPackTilt({ rx: -ny * 12, ry: nx * 15 });
              }
            : undefined
        }
        onPointerLeave={
          selected.item.kind === "pack" ? () => setPackTilt(null) : undefined
        }
      >
        <div className={s.inspectorArtGlow} aria-hidden="true" />
        <span className={s.cardBadgeRow}>
          <span>
            {selected.isMine && <span className={s.mineBadge}>Yours</span>}
          </span>
          {selected.item.kind === "card" &&
            isSpecialFinish(selected.item.finish) && (
              <span className={s.foilPill}>{selected.item.finish}</span>
            )}
        </span>
        <div
          className={s.inspectorArtFrame}
          style={
            selected.item.kind === "pack"
              ? {
                  transform: packTilt
                    ? `perspective(820px) rotateX(${packTilt.rx.toFixed(2)}deg) rotateY(${packTilt.ry.toFixed(2)}deg) scale(1.03)`
                    : "perspective(820px) rotateX(0deg) rotateY(0deg) scale(1)",
                  transition: packTilt
                    ? "transform 80ms linear"
                    : "transform 280ms cubic-bezier(0.22, 1, 0.36, 1)",
                }
              : undefined
          }
        >
          <ListingArt item={selected.item} interactiveFoil hideFinishTag />
        </div>
      </div>

      <div className={s.inspectorHeader}>
        <h3 className={s.inspectorTitle}>{listingName(selected.item)}</h3>
        <p className={s.inspectorEyebrow}>
          {selected.item.kind === "card"
            ? isSpecialFinish(selected.item.finish)
              ? `${selected.item.setCode ?? selected.item.setName} · ${selected.item.finish}`
              : (selected.item.setCode ?? selected.item.setName)
            : selected.item.setName}
        </p>
      </div>

      <div className={s.bidAskCard}>
        <div className={s.bidAskHead}>
          <span className={s.bidAskLabel}>
            {selected.isMine ? "Your listing" : "Buy now"}
          </span>
          <span className={s.bidAskSub}>
            {`${formatQuantity(selected.item.kind, selected.quantity)} at price`}
          </span>
        </div>
        <div className={s.bidAskPrice}>
          <CoinAmount
            amount={selectedShowPerEach ? selectedUnitPrice : selected.total}
            iconSrc={COIN}
          />
          {selectedShowPerEach && (
            <span className={s.productPriceUnit}>/ ea</span>
          )}
        </div>

        {canSelectListingQty(selected) && (
          <div
            className={s.qtyStepper}
            role="group"
            aria-label="Select quantity"
          >
            <span className={s.specLabel}>Quantity</span>
            <div className={s.qtyControls}>
              <button
                type="button"
                className={s.qtyBtn}
                aria-label="Decrease quantity"
                disabled={activeListingQty <= 1}
                onClick={() => setBuyQty((q) => Math.max(1, q - 1))}
              >
                −
              </button>
              <span className={s.qtyValue}>{activeListingQty}</span>
              <button
                type="button"
                className={s.qtyBtn}
                aria-label="Increase quantity"
                disabled={activeListingQty >= selected.quantity}
                onClick={() =>
                  setBuyQty((q) => Math.min(selected.quantity, q + 1))
                }
              >
                +
              </button>
              <button
                type="button"
                className={s.qtyMaxBtn}
                disabled={activeListingQty === selected.quantity}
                onClick={() => setBuyQty(selected.quantity)}
              >
                Max
              </button>
            </div>
          </div>
        )}

        {selected.isMine ? (
          <button
            ref={actionButton}
            type="button"
            className={s.inspectorAction}
            data-tone="danger"
            aria-haspopup="dialog"
            disabled={!ready?.canTrade}
            onClick={() => {
              returnTarget.current = actionButton.current;
              setCancelling(selected);
            }}
          >
            Cancel listing
          </button>
        ) : (
          <button
            ref={actionButton}
            type="button"
            className={s.inspectorAction}
            aria-haspopup="dialog"
            onClick={() => {
              returnTarget.current = actionButton.current;
              setBuying(selected);
            }}
          >
            {activeListingTotal !== null ? (
              <>
                {canSelectListingQty(selected)
                  ? `Buy ${activeListingQty} for ${activeListingTotal.toLocaleString("en-US")}`
                  : `Buy for ${activeListingTotal.toLocaleString("en-US")}`}
                <img className={s.inlineCoinBtn} src={COIN} alt="" />
              </>
            ) : (
              "Buy"
            )}
          </button>
        )}
      </div>

      {ready?.placeBuyOrder && (
        <div className={s.bidAskCard}>
          <div className={s.bidAskHead}>
            <span className={s.bidAskLabel}>Buy orders</span>
            <span className={s.bidAskSub}>
              {selectedOrders.length > 0
                ? `${totalBidQuantity} requested`
                : "No open bids"}
            </span>
          </div>

          {highestBid && (
            <div className={s.bidAskPrice}>
              <CoinAmount amount={highestBid.unitPriceCoins} iconSrc={COIN} />
              <span className={s.productPriceUnit}>/ ea</span>
            </div>
          )}

          <div
            className={
              bestFillableBid && ready.fillBuyOrder
                ? s.bidAskActions
                : undefined
            }
          >
            {bestFillableBid && ready.fillBuyOrder && (
              <button
                ref={sellOrderButton}
                type="button"
                className={s.inspectorActionSecondary}
                aria-haspopup="dialog"
                onClick={() => setSellingOrder(bestFillableBid)}
              >
                {`Sell now ${bestFillableBid.unitPriceCoins.toLocaleString("en-US")}`}
                <img className={s.inlineCoin} src={COIN} alt="" />
              </button>
            )}
            <button
              ref={buyOrderButton}
              type="button"
              className={s.inspectorActionSecondary}
              aria-haspopup="dialog"
              disabled={buyOrderTargets.length === 0}
              onClick={() => setIsPlacingOrder(true)}
            >
              Place bid
            </button>
          </div>
        </div>
      )}
    </div>
  ) : null;

  const isEmptyMarket = ready !== null && ready.listings.length === 0;
  const arrival = useArrival(shown.length > 0);
  const showDesktopInspector = !isCompact && selected !== null;

  return (
    <section className={s.ledgerPage} aria-label="Market">
      <div
        className={s.toolbar}
        role="toolbar"
        aria-label="Market controls"
        aria-controls="market-listings-grid"
      >
        <div className={s.search}>
          <TextField
            type="search"
            label="Search market"
            placeholder="Search cards, sealed products, sets…"
            value={query.search}
            onValueChange={(value) => update({ search: value })}
            hideLabel
            treatment="compact-form"
          />
        </div>

        <button
          ref={filtersButton}
          type="button"
          className={s.capsule}
          aria-expanded={isFilterOpen}
          aria-haspopup="dialog"
          disabled={!ready}
          onClick={() => setIsFilterOpen((open) => !open)}
        >
          <SlidersHorizontal className={s.chevronIcon} aria-hidden="true" />
          Filters
          {count > 0 && <span className={s.capsuleCount}>{count}</span>}
        </button>

        <div className={s.toolbarSpacer} aria-hidden="true" />

        <div
          className={s.toolbarActions}
          role="group"
          aria-label="Market actions"
        >
          <div className={s.sortWrap}>
            <SelectMenu
              label="Sort listings"
              {...(isPhone ? {} : { valuePrefix: "Sort: " })}
              value={query.sort}
              options={sorts.map((sort) => ({
                value: sort,
                label: SORT_LABELS[sort],
              }))}
              onValueChange={(value) => update({ sort: value as ListingSort })}
              disabled={!ready}
            />
          </div>
          <button
            ref={createButton}
            type="button"
            className={s.primaryPill}
            aria-haspopup="dialog"
            disabled={!ready?.canTrade}
            onClick={() => setIsCreating(true)}
          >
            <Plus className={s.chevronIcon} aria-hidden="true" />
            New listing
          </button>
        </div>
      </div>

      {chips.length > 0 && (
        <div className={cards.chips} aria-label="Active filters" role="group">
          <AnimatePresence initial={false}>
            {chips.map((chip) => (
              <FilterChip
                key={chip.key}
                label={chip.label}
                onRemove={chip.remove}
              />
            ))}
          </AnimatePresence>
          <button
            type="button"
            className={cards.clearFilters}
            onClick={resetFilters}
          >
            Clear filters
          </button>
        </div>
      )}

      <div
        className={showDesktopInspector ? s.splitGrid : s.splitGridSolo}
      >
        <div
          className={s.productScroll}
          id="market-listings-grid"
          ref={scrollRegion}
        >
          <h2 ref={listHeading} className={s.srOnly} tabIndex={-1}>
            Listings
          </h2>

          {shown.length > 0 ? (
            <div
              className={s.productGrid}
              role="region"
              aria-label="Marketplace listings"
            >
              {shown.map((listing, index) => {
                const isSelected = !isCompact && listing.id === selected?.id;
                const name = listingName(listing.item);
                const isFoil =
                  listing.item.kind === "card" &&
                  isSpecialFinish(listing.item.finish);
                const unitPrice = listingUnitPrice(listing);
                const showPerEach = unitPrice !== null && listing.quantity > 1;
                const topBid = listing.assetId
                  ? (buyOrdersByAsset.get(listing.assetId)?.[0] ?? null)
                  : null;
                return (
                  <motion.div
                    key={listing.id}
                    data-listing={listing.id}
                    {...arrival.item(index)}
                  >
                    <button
                      type="button"
                      className={s.productCard}
                      aria-pressed={isSelected}
                      onClick={() => {
                        select(listing.id);
                        if (isCompact) setIsInspecting(true);
                      }}
                    >
                      <span className={s.productArtBox}>
                        <span className={s.cardBadgeRow}>
                          <span>
                            {listing.isMine && (
                              <span className={s.mineBadge}>Yours</span>
                            )}
                          </span>
                          {isFoil && listing.item.kind === "card" && (
                            <span className={s.foilPill}>
                              {listing.item.finish}
                            </span>
                          )}
                        </span>
                        <span className={s.productArtInner}>
                          <ListingArt item={listing.item} hideFinishTag />
                        </span>
                      </span>

                      <span className={s.productBody}>
                        <span className={s.productPriceRow}>
                          <span className={s.productPrice}>
                            <CoinAmount
                              amount={showPerEach ? unitPrice : listing.total}
                              iconSrc={COIN}
                            />
                            {showPerEach && (
                              <span className={s.productPriceUnit}>/ ea</span>
                            )}
                          </span>
                          {topBid && (
                            <span className={s.productBidHint}>
                              {`Bid ${topBid.unitPriceCoins.toLocaleString("en-US")}`}
                              <img
                                className={s.inlineCoin}
                                src={COIN}
                                alt=""
                              />
                            </span>
                          )}
                        </span>
                        <span className={s.productTitle}>{name}</span>
                        <span className={s.productMeta}>
                          {listing.item.kind === "card"
                            ? `${listing.item.setCode ?? listing.item.setName} · ${listing.quantity} listed`
                            : `${formatQuantity("pack", listing.quantity)} listed`}
                        </span>
                      </span>
                    </button>
                  </motion.div>
                );
              })}
              {ready?.isAppending && (
                <p className={cards.appending} role="status">
                  <span className={cards.smallSpinner} aria-hidden="true" />
                  Loading more listings…
                </p>
              )}
            </div>
          ) : (
            <div className={`${cards.center} ${s.quiet}`}>
              {source.status === "loading" ||
              (ready?.isAppending && ready.listings.length === 0) ? (
                <p className={cards.loading} role="status">
                  <span className={cards.spinner} aria-hidden="true" />
                  Loading listings…
                </p>
              ) : source.status === "signed-out" ||
                source.status === "unregistered" ? (
                <EmptyState {...GAP_COPY[source.status]} />
              ) : source.status === "unavailable" ||
                ready?.isUnread ? null : query.mine &&
                !ready?.listings.some((listing) => listing.isMine) ? (
                <EmptyState title="No active listings." />
              ) : isEmptyMarket ? (
                <EmptyState title="No listings yet." />
              ) : (
                <EmptyState
                  title="No matching listings."
                  {...(count > 0
                    ? {
                        action: (
                          <ActionButton
                            treatment="compact-form"
                            onClick={resetFilters}
                          >
                            Clear filters
                          </ActionButton>
                        ),
                      }
                    : {})}
                />
              )}
            </div>
          )}
        </div>

        {showDesktopInspector && (
          <aside
            className={s.inspectorCard}
            aria-label="Selected listing"
            inert={isFilterOpen || undefined}
            data-covered={isFilterOpen || undefined}
          >
            <motion.div
              key={selected.id}
              className={s.inspectorSettle}
              initial={{ opacity: 0, y: m.travel / 3 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: m.duration.marker, ease: m.ease.arrive }}
            >
              {inspector}
            </motion.div>
          </aside>
        )}
      </div>

      {isFilterOpen && filters && !isCompact && (
        <FilterPanel
          onClose={() => {
            setIsFilterOpen(false);
            filtersButton.current?.focus();
          }}
          onReset={resetFilters}
        >
          {filters}
        </FilterPanel>
      )}
      {isCompact && (
        <Dialog
          open={isFilterOpen && !!filters}
          title="Filters"
          onClose={() => setIsFilterOpen(false)}
          actions={
            <ActionButton treatment="compact-form" onClick={resetFilters}>
              Reset filters
            </ActionButton>
          }
        >
          {filters}
        </Dialog>
      )}
      {isCompact && selected && (
        <Dialog
          open={isInspecting && !buying && !cancelling}
          title={listingName(selected.item)}
          onClose={() => setIsInspecting(false)}
        >
          {inspector}
        </Dialog>
      )}

      {ready && (
        <>
          <BuyDialog
            open={buying !== null || operation?.kind === "buy"}
            listing={buying}
            initialQuantity={activeListingQty}
            operation={operation}
            balance={ready.balance}
            canTrade={ready.canTrade}
            onBuy={() => {
              const target =
                operation?.kind === "buy" ? operation.listing : buying;
              if (target) ready.buy(target.id);
            }}
            {...(ready.buyPartial
              ? {
                  onBuyPartial: (quantity: number) => {
                    const target =
                      operation?.kind === "buy" ? operation.listing : buying;
                    if (target) ready.buyPartial?.(target.id, quantity);
                  },
                }
              : {})}
            onCheck={ready.checkStatus}
            onClose={() => {
              if (operation?.kind === "buy") ready.dismissOperation();
              setBuying(null);
            }}
            returnFocusRef={returnTarget}
          />
          <CancelDialog
            open={cancelling !== null || operation?.kind === "cancel"}
            listing={cancelling}
            operation={operation}
            onCancelListing={() => {
              const target =
                operation?.kind === "cancel" ? operation.listing : cancelling;
              if (target) ready.cancel(target.id);
            }}
            onCheck={ready.checkStatus}
            onClose={() => {
              if (operation?.kind === "cancel") ready.dismissOperation();
              setCancelling(null);
            }}
            returnFocusRef={returnTarget}
          />
          <CreateListingDialog
            open={isCreating || operation?.kind === "create"}
            assets={ready.assets}
            buyTargets={buyOrderTargets}
            balance={ready.balance}
            topBidByAsset={topBidByAsset}
            lowestAskByAsset={lowestAskByAsset}
            operation={operation}
            canTrade={ready.canTrade}
            onCreate={ready.create}
            {...(ready.placeBuyOrder
              ? {
                  onPlaceBuyOrder: async (input) => {
                    const res = await ready.placeBuyOrder!(input);
                    if (res.ok) {
                      setOrderNotice(
                        `Bid placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} coins).`,
                      );
                    }
                    return res;
                  },
                }
              : {})}
            onCheck={ready.checkStatus}
            onDismissRejection={ready.dismissOperation}
            onClose={() => setIsCreating(false)}
            returnFocusRef={createButton}
          />
          {ready.placeBuyOrder && (
            <BuyOrderDialog
              open={isPlacingOrder}
              targets={buyOrderTargets}
              initialAssetId={selected?.assetId ?? null}
              balance={ready.balance}
              lowestAsk={selectedUnitPrice}
              highestBid={highestBid?.unitPriceCoins ?? null}
              onPlace={async (input) => {
                const res = await ready.placeBuyOrder!(input);
                if (res.ok) {
                  setOrderNotice(
                    `Bid placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} coins).`,
                  );
                }
                return res;
              }}
              onClose={() => setIsPlacingOrder(false)}
              returnFocusRef={buyOrderButton}
            />
          )}
          {ready.fillBuyOrder && (
            <SellToBuyOrderDialog
              open={sellingOrder !== null}
              order={sellingOrder}
              onSell={async (order, qty) => {
                const res = await ready.fillBuyOrder!(order.id, qty);
                if (res.ok) {
                  const payout = qty * order.unitPriceCoins;
                  setOrderNotice(
                    `Sold ${qty} × ${listingName(order.item)} for ${payout.toLocaleString("en-US")} coins.`,
                  );
                }
                return res;
              }}
              onClose={() => setSellingOrder(null)}
              returnFocusRef={sellOrderButton}
            />
          )}
        </>
      )}

      <FeedbackMessages
        label="Market messages"
        presentation="toast"
        items={messages}
      />
    </section>
  );
}
