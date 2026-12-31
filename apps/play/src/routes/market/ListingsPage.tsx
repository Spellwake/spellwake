import {
  useCallback,
  useDeferredValue,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useReducer,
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
import { AnimatePresence } from "motion/react";
import { LoaderCircle, Plus, SlidersHorizontal } from "@spellwake/ui/icons";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  FilterChip,
  QuantityStepper,
  TextField,
} from "@spellwake/ui";
import { useAccountSummary } from "../../data/account";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  InspectorStage,
  SplitStageSkeleton,
  useImageFoldReady,
} from "../../components/stage";
import {
  buildCardFilterChips,
  CARD_COLORS,
  RARITIES,
} from "../../collection/card-sources";
import {
  FINISH_LABELS,
  KIND_LABELS,
  MAX_MARKET_BUY_QTY,
  listingFilterCount,
  displayListingName,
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
import { SetBadge } from "../../components/SetBadge";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useShellLayout } from "../../lib/display-scale";
import { toArtCropUrl } from "../../data/scryfall-images";
import { useSetShowcaseArt } from "../packs/pack-assets";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { FilterPanel } from "../cards/FilterPanel";
import * as cards from "../cards/cards.css";
import { BuyOrderDialog, type BuyOrderTarget } from "./BuyOrderDialog";
import { CreateListingDialog } from "./CreateListingDialog";
import {
  COIN,
  formatDisplayTreatment,
  ListingArt,
  SellToBuyOrderDialog,
} from "./ListingDialogs";
import { ListingFilters } from "./ListingFilters";
import {
  cardHasHoverFoilStage,
  clearElementTilt,
  unifiedTileTilt,
} from "../cards/card-tilt";
import * as s from "./market.css";

function ListingGridTile({
  listing,
  index,
  isSelected,
  unitPrice,
  topBid,
  otherCopies,
  onSelect,
}: {
  listing: Listing;
  index: number;
  isSelected: boolean;
  unitPrice: number | null;
  topBid: BuyOrder | null;
  otherCopies: number;
  onSelect: () => void;
}): ReactElement {
  const artRef = useRef<HTMLSpanElement>(null);
  const isFoilCard =
    listing.item.kind === "card" && cardHasHoverFoilStage(listing.item);

  useLayoutEffect(() => {
    if (isFoilCard) clearElementTilt(artRef.current);
  }, [isFoilCard]);

  const name = listingName(listing.item);
  const showPerEach = unitPrice !== null;
  const moreSuffix =
    otherCopies > 0 ? ` + ${otherCopies.toLocaleString()} more` : "";

  return (
    <div data-listing={listing.id}>
      <button
        type="button"
        className={s.productCard}
        aria-pressed={isSelected}
        onClick={onSelect}
        {...unifiedTileTilt(artRef, { scale: 1.035, isFoilCard })}
      >
        <span className={s.productArtBox}>
          <span ref={artRef} className={s.productArtInner}>
            <ListingArt
              item={listing.item}
              hideFinishTag
              eager={index < 12}
            />
          </span>
        </span>

        <span className={s.productBody}>
          <span className={s.productPriceRow}>
            <span className={s.productPrice}>
              <CoinAmount
                amount={showPerEach ? unitPrice : listing.total}
                iconSrc={COIN}
                unit={showPerEach ? "/ ea" : undefined}
              />
            </span>
            {topBid && (
              <span className={s.productBidHint}>
                {`Bid ${topBid.unitPriceCoins.toLocaleString("en-US")}`}
                <img className={s.inlineCoin} src={COIN} alt="" />
              </span>
            )}
          </span>
          <span className={s.productTitle}>{name}</span>
          <span className={s.productMeta}>
            <SetBadge
              setCode={listing.item.setCode}
              setName={listing.item.setName}
              size="sm"
            />
            {`· ${listing.quantity.toLocaleString()} listed${moreSuffix}`}
          </span>
        </span>
      </button>
    </div>
  );
}

const KINDS = Object.keys(KIND_LABELS) as ListingKind[];
const FINISHES = Object.keys(FINISH_LABELS) as Finish[];
const SORTS = Object.keys(SORT_LABELS) as ListingSort[];
const GAP_COPY = {
  "signed-out": { title: "Sign in to use the market" },
  unregistered: { title: "Finish creating your account" },
} as const;

/** Everything Listings is narrowed and ordered by lives in the address, so returning restores it. */
const queryParsers = {
  q: parseAsString.withDefault(""),
  kind: parseAsStringLiteral(KINDS).withDefault("all"),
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
  ub: parseAsBoolean.withDefault(true),
  pmin: parseAsInteger,
  pmax: parseAsInteger,
  listing: parseAsString,
};

const formatQuantity = (kind: "card" | "pack", qty: number): string =>
  kind === "pack"
    ? `${qty.toLocaleString()} ${qty === 1 ? "pack" : "packs"}`
    : `${qty.toLocaleString()} ${qty === 1 ? "copy" : "copies"}`;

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
  const [filterKey, resetDrafts] = useReducer((key: number) => key + 1, 0);
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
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
    includeUniversesBeyond: facets?.universesBeyond ? params.ub : true,
    priceMin: params.pmin,
    priceMax: params.pmax,
  };
  const queryKey = JSON.stringify(query);
  const deferredQueryKey = useDeferredValue(queryKey);
  useScrollTopOnChange(scrollRegion, queryKey);
  const listingAssetKey = useCallback((listing: Listing): string => {
    if (listing.assetId) return `asset:${listing.assetId}`;
    return listing.item.kind === "card"
      ? `card:${listing.item.cardId}:${listing.item.setCode ?? ""}:${listing.item.number ?? ""}:${listing.item.finish}`
      : `pack:${listing.item.setCode ?? ""}:${listing.item.product}`;
  }, []);
  const allListings = useMemo(() => ready?.listings ?? [], [ready?.listings]);
  // Deduplicate Marketplace by unique printing/SKU, surfacing the lowest
  // available unit ask across all active listings (including your own) while
  // totalListedByAsset tracks full supply.
  const marketListings = useMemo(() => {
    const unitAsk = (listing: Listing): number =>
      listing.total !== null && listing.quantity > 0
        ? listing.total / listing.quantity
        : Number.POSITIVE_INFINITY;
    const bestByAsset = new Map<string, Listing>();
    for (const listing of allListings) {
      const key = listingAssetKey(listing);
      const current = bestByAsset.get(key);
      if (
        !current ||
        unitAsk(listing) < unitAsk(current) ||
        (unitAsk(listing) === unitAsk(current) &&
          listing.id.localeCompare(current.id) < 0)
      ) {
        bestByAsset.set(key, listing);
      }
    }
    return [...bestByAsset.values()];
  }, [allListings, listingAssetKey]);
  const shown = useMemo(
    () =>
      ready
        ? matchListings(
            marketListings,
            JSON.parse(deferredQueryKey) as ListingQuery,
          )
        : [],
    [ready, marketListings, deferredQueryKey],
  );
  const sets = useMemo(
    () => listingSets(marketListings, query.kind),
    [marketListings, query.kind],
  );
  const totalListedByAsset = useMemo(() => {
    const totals = new Map<string, number>();
    for (const listing of allListings) {
      const key = listingAssetKey(listing);
      totals.set(key, (totals.get(key) ?? 0) + listing.quantity);
    }
    return totals;
  }, [allListings, listingAssetKey]);
  const myListedAssetKeys = useMemo(() => {
    const keys = new Set<string>();
    for (const listing of allListings) {
      if (listing.isMine) keys.add(listingAssetKey(listing));
    }
    return keys;
  }, [allListings, listingAssetKey]);
  const otherCopiesOf = useCallback(
    (listing: Listing): number => {
      const total = totalListedByAsset.get(listingAssetKey(listing)) ?? listing.quantity;
      return Math.max(0, total - listing.quantity);
    },
    [totalListedByAsset, listingAssetKey],
  );
  const selected =
    shown.find((listing) => listing.id === params.listing) ?? shown[0] ?? null;

  const update = useCallback(
    (next: Partial<ListingQuery>) => {
      void setParams({
        ...("search" in next ? { q: next.search || null } : {}),
        ...("kind" in next ? { kind: next.kind ?? null } : {}),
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
        ...("includeUniversesBeyond" in next
          ? { ub: next.includeUniversesBeyond === false ? false : null }
          : {}),
        ...("priceMin" in next ? { pmin: next.priceMin ?? null } : {}),
        ...("priceMax" in next ? { pmax: next.priceMax ?? null } : {}),
      });
    },
    [setParams],
  );

  const resetFilters = (): void => {
    resetDrafts();
    update({
      kind: "all",
      format: null,
      sets: [],
      colors: [],
      colorless: false,
      types: [],
      rarities: [],
      manaMin: null,
      manaMax: null,
      finish: "any",
      includeUniversesBeyond: true,
      priceMin: null,
      priceMax: null,
    });
  };

  const select = (id: string | null) =>
    void setParams({ listing: id }, { history: "replace" });

  const lastShown = useRef<readonly Listing[]>([]);
  useEffect(() => {
    if (shown.length > 0) lastShown.current = shown;
  }, [shown]);

  // Incrementally reveal tiles so large markets don't mount 100+ frosted-glass
  // DOM nodes and 3D stills at once, matching SupplyPage's smooth windowing.
  const INITIAL_VISIBLE_LISTINGS = 28;
  const [visibleLimit, setVisibleLimit] = useState(INITIAL_VISIBLE_LISTINGS);
  const sentinelRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setVisibleLimit(INITIAL_VISIBLE_LISTINGS);
  }, [deferredQueryKey]);

  const selectedIndex = selected
    ? shown.findIndex((entry) => entry.id === selected.id)
    : -1;
  const isSelectedMounted =
    selectedIndex >= 0 && selectedIndex < visibleLimit;
  useEffect(() => {
    if (selectedIndex >= visibleLimit) {
      setVisibleLimit(Math.min(shown.length, selectedIndex + 12));
    }
  }, [selectedIndex, visibleLimit, shown.length]);

  const hasMoreListings = shown.length > visibleLimit;
  useEffect(() => {
    const sentinel = sentinelRef.current;
    if (!sentinel || !hasMoreListings) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setVisibleLimit((limit) => Math.min(shown.length, limit + 28));
        }
      },
      { root: scrollRegion.current, rootMargin: "420px 0px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMoreListings, shown.length, visibleLimit]);

  const pagedShown = useMemo(
    () => shown.slice(0, visibleLimit),
    [shown, visibleLimit],
  );

  const isDataLoading =
    shown.length === 0 &&
    (source.status === "loading" ||
      (ready?.isAppending && ready.listings.length === 0));
  const foldImageUrls = useMemo(
    () =>
      pagedShown
        .slice(0, 12)
        .map((listing) =>
          listing.item.kind === "card" ? listing.item.faceUrl : null,
        ),
    [pagedShown],
  );
  const foldReady = useImageFoldReady(foldImageUrls, !isDataLoading, {
    limit: 12,
    timeoutMs: 1200,
  });
  const showSkeleton = isDataLoading || (pagedShown.length > 0 && !foldReady);

  const completed = ready?.completed ?? null;
  const handled = useRef<typeof completed>(null);
  useEffect(() => {
    if (!completed || handled.current === completed) return;
    handled.current = completed;
    if (completed.kind === "bought") {
      setBuyQty(1);
      const isPartial =
        completed.quantity !== undefined &&
        completed.quantity < completed.listing.quantity;
      if (isPartial) return;
      const boughtAssetKey = listingAssetKey(completed.listing);
      const nextSameAsset = marketListings.find(
        (listing) =>
          listing.id !== completed.listing.id &&
          listingAssetKey(listing) === boughtAssetKey,
      );
      if (nextSameAsset) {
        select(nextSameAsset.id);
        return;
      }
      if (isCompact) setIsInspecting(false);
      const next = nextSelection(lastShown.current, completed.listing.id);
      select(next);
      if (!next) returnTarget.current = listHeading.current;
    } else if (completed.kind === "created") {
      setIsCreating(false);
    }
  }, [completed, isCompact, listingAssetKey, marketListings]);

  const selectedId = selected?.id ?? null;
  useEffect(() => {
    if (!selectedId || !isSelectedMounted) return;
    scrollRegion.current
      ?.querySelector<HTMLElement>(`[data-listing="${CSS.escape(selectedId)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [selectedId, isSelectedMounted]);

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
  const count = listingFilterCount(query) + (query.kind !== "all" ? 1 : 0);

  const showCardFacets = query.kind === "all" || query.kind === "cards";
  const cardChips = showCardFacets
    ? buildCardFilterChips(query, sets, update)
    : [
        ...(!query.includeUniversesBeyond
          ? [
              {
                key: "ub",
                label: "No Universes Beyond",
                remove: () => update({ includeUniversesBeyond: true }),
              },
            ]
          : []),
        ...query.sets.map((key) => ({
          key: `set-${key}`,
          label: sets.find((set) => set.key === key)?.code ?? key,
          remove: () =>
            update({ sets: query.sets.filter((value) => value !== key) }),
        })),
      ];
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
    ...cardChips,
    ...(query.priceMin !== null || query.priceMax !== null
      ? [
          {
            key: "price",
            label: `${query.priceMin ?? 0}–${query.priceMax ?? "any"}`,
            remove: () => update({ priceMin: null, priceMax: null }),
          },
        ]
      : []),
  ];

  const messages = [
    ...(ready?.failure
      ? [
          {
            id: "read",
            tone: "error" as const,
            text: ready.failure,
            onDismiss: ready.dismissFailure,
          },
        ]
      : []),
    ...(operation?.kind === "buy" &&
    (operation.stage.kind === "rejected" ||
      operation.stage.kind === "unconfirmed")
      ? [
          {
            id: `buy-${operation.listing.id}`,
            tone: "error" as const,
            text:
              operation.stage.kind === "rejected"
                ? operation.stage.message
                : "Purchase unconfirmed. Check its status before buying again.",
            onDismiss:
              operation.stage.kind === "rejected"
                ? ready?.dismissOperation
                : undefined,
          },
        ]
      : []),
    ...(completed && ready
      ? [
          {
            id: "done",
            tone: "success" as const,
            text:
              completed.kind === "bought"
                ? purchasedMessage(completed.listing, completed.quantity)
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
  useToastFeedback(messages);

  const buyOrderTargets = useMemo<readonly BuyOrderTarget[]>(() => {
    if (!ready) return [];
    const byId = new Map<string, BuyOrderTarget>();
    for (const listing of allListings) {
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
    for (const pack of ready.catalogPacks ?? []) {
      if (!byId.has(pack.assetId)) {
        byId.set(pack.assetId, {
          assetId: pack.assetId,
          item: pack.item,
          referenceUnitPrice: null,
        });
      }
    }
    return [...byId.values()].sort((a, b) =>
      listingName(a.item).localeCompare(listingName(b.item)),
    );
  }, [ready, allListings]);

  const filters =
    ready && facets ? (
      <ListingFilters
        key={filterKey}
        query={query}
        facets={facets}
        sets={sets}
        onChange={update}
      />
    ) : null;

  const canSelectListingQty = (listing: Listing): boolean =>
    Boolean(ready?.buyPartial) &&
    listing.quantity > 1 &&
    listing.total !== null &&
    listing.total % listing.quantity === 0;

  const listingMaxBuyQty = (listing: Listing): number =>
    Math.max(1, Math.min(listing.quantity, MAX_MARKET_BUY_QTY));

  const listingUnitPrice = (listing: Listing): number | null => {
    if (listing.total === null || listing.quantity < 1) return null;
    if (listing.quantity === 1) return listing.total;
    return listing.total % listing.quantity === 0
      ? listing.total / listing.quantity
      : null;
  };

  const selectedMaxBuyQty = selected ? listingMaxBuyQty(selected) : 1;
  const activeListingQty = selected
    ? canSelectListingQty(selected)
      ? Math.max(1, Math.min(selectedMaxBuyQty, buyQty))
      : selected.quantity
    : 1;

  const activeListingTotal = selected
    ? selected.total !== null
      ? canSelectListingQty(selected)
        ? (selected.total / selected.quantity) * activeListingQty
        : selected.total
      : null
    : null;

  const activeBuyOperation =
    selected && operation?.kind === "buy" && operation.listing.id === selected.id
      ? operation
      : null;
  const isBuyingSelected =
    activeBuyOperation?.stage.kind === "pending" ||
    (activeBuyOperation?.stage.kind === "unconfirmed" &&
      activeBuyOperation.stage.isChecking);
  const isBuyUnconfirmed = activeBuyOperation?.stage.kind === "unconfirmed";
  const shortOfCoins =
    activeListingTotal !== null &&
    ready?.balance !== null &&
    ready?.balance !== undefined &&
    activeListingTotal > ready.balance;

  const hasOwnListingForSelected = selected
    ? selected.isMine || myListedAssetKeys.has(listingAssetKey(selected))
    : false;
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
  const hasOwnBuyOrderForSelected = selectedOrders.some(
    (order) => order.isMine,
  );
  const bestFillableBid = hasOwnBuyOrderForSelected
    ? null
    : (selectedOrders.find((order) => !order.isMine) ?? null);
  const totalBidQuantity = selectedOrders.reduce(
    (sum, order) => sum + order.quantity,
    0,
  );

  const selectedUnitPrice = selected ? listingUnitPrice(selected) : null;

  const selectedPackShowcase = useSetShowcaseArt(
    selected?.item.kind === "pack" ? (selected.item.setCode ?? null) : null,
    selected?.item.kind === "pack",
  );
  const selectedCardBlurred = useContentWarningBlurred(
    selected?.item.kind === "card" ? selected.item.name : "",
  );
  const selectedArtUrl = selected
    ? selected.item.kind === "card"
      ? selectedCardBlurred
        ? null
        : toArtCropUrl(selected.item.artUrl ?? selected.item.faceUrl)
      : (selected.item.keyArtUrl ?? selectedPackShowcase.artUrl)
    : null;

  const inspector = selected ? (
    <div className={s.inspectorBody}>
      <div className={s.inspectorArtStage}>
        <div className={s.inspectorArtFrame}>
          {selected.item.kind === "card" ? (
            <CardPreviewStage
              url={selected.item.faceUrl}
              backUrl={selected.item.backUrl ?? null}
              name={selected.item.name}
              finish={selected.item.finish}
              setCode={selected.item.setCode}
              layout={selected.item.layout}
              typeLine={selected.item.type}
              collectorNumber={selected.item.number}
              promoTypes={selected.item.promoTypes ?? null}
              borderColor={selected.item.borderColor ?? null}
              squareCorners={selected.item.squareCorners === true}
              serialNumber={selected.item.serialNumber ?? null}
              neonColor={selected.item.neonColor}
              patternKind={selected.item.patternKind}
              showControls
              hideFinishTag
            />
          ) : (
            <ListingArt item={selected.item} interactiveFoil hideFinishTag />
          )}
        </div>
      </div>

      <div className={s.inspectorHeader}>
        <h3 className={s.inspectorTitle}>
          {displayListingName(selected.item)}
        </h3>
        <p className={s.inspectorEyebrow}>
          <SetBadge
            setCode={selected.item.setCode}
            setName={selected.item.setName}
            variant="full"
            size="sm"
          />
          {selected.item.kind === "card" &&
            formatDisplayTreatment(selected.item.finish) && (
              <span style={{ whiteSpace: "nowrap" }}>
                {`· ${formatDisplayTreatment(selected.item.finish)}`}
              </span>
            )}
        </p>
      </div>

      <div className={s.bidAskCard}>
        <div className={s.bidAskHead}>
          <span className={s.bidAskLabel}>Buy now</span>
          <span className={s.bidAskSubStack}>
            <span className={s.bidAskSub}>
              {`${formatQuantity(selected.item.kind, selected.quantity)} at price`}
            </span>
            {otherCopiesOf(selected) > 0 && (
              <span className={s.bidAskMore}>
                {`+ ${otherCopiesOf(selected).toLocaleString()} more`}
              </span>
            )}
          </span>
        </div>
        <div className={s.bidAskPrice}>
          <CoinAmount
            amount={selectedUnitPrice ?? selected.total}
            iconSrc={COIN}
            unit={selectedUnitPrice !== null ? "/ ea" : undefined}
          />
        </div>

        {!hasOwnListingForSelected && (
          <QuantityStepper
            label="Quantity"
            value={activeListingQty}
            min={1}
            max={selectedMaxBuyQty}
            showMax
            disabled={
              !canSelectListingQty(selected) ||
              isBuyingSelected ||
              isBuyUnconfirmed
            }
            onChange={setBuyQty}
          />
        )}

        <>
          <button
            ref={actionButton}
            type="button"
            className={s.inspectorAction}
            disabled={
              hasOwnListingForSelected ||
              isBuyingSelected ||
              (!isBuyUnconfirmed &&
                (!ready?.canTrade ||
                  activeListingTotal === null ||
                  shortOfCoins))
            }
              onClick={() => {
                if (!ready || hasOwnListingForSelected) return;
                if (isBuyUnconfirmed) {
                  ready.checkStatus();
                  return;
                }
                if (activeBuyOperation?.stage.kind === "rejected") {
                  ready.dismissOperation();
                }
                if (
                  canSelectListingQty(selected) &&
                  ready.buyPartial &&
                  activeListingQty < selected.quantity
                ) {
                  ready.buyPartial(selected.id, activeListingQty);
                } else {
                  ready.buy(selected.id);
                }
              }}
            >
              {hasOwnListingForSelected ? (
                "Listed by you"
              ) : isBuyingSelected ? (
                <LoaderCircle
                  className={s.buttonSpinner}
                  aria-label="Buying"
                />
              ) : isBuyUnconfirmed ? (
                "Check status"
              ) : activeListingTotal !== null ? (
                <>
                  {`Buy ${activeListingQty} for ${activeListingTotal.toLocaleString("en-US")}`}
                  <img className={s.inlineCoinBtn} src={COIN} alt="" />
                </>
              ) : (
                "Buy"
              )}
            </button>
          </>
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
              <CoinAmount
                amount={highestBid.unitPriceCoins}
                iconSrc={COIN}
                unit="/ ea"
              />
            </div>
          )}

          <div
            className={
              (bestFillableBid || hasOwnBuyOrderForSelected) &&
              ready.fillBuyOrder
                ? s.bidAskActions
                : undefined
            }
          >
            {hasOwnBuyOrderForSelected && ready.fillBuyOrder ? (
              <button
                type="button"
                className={s.inspectorActionSecondary}
                disabled
              >
                Bid by you
              </button>
            ) : (
              bestFillableBid &&
              ready.fillBuyOrder && (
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
              )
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

  const isEmptyMarket = ready !== null && marketListings.length === 0;
  const showDesktopInspector = !isCompact && selected !== null;

  const { data: accountSummary } = useAccountSummary();
  const tradeRestricted = accountSummary?.tradeRestricted === true;
  const activeListingCount = useMemo(
    () => (ready ? ready.listings.filter((l) => l.isMine).length : 0),
    [ready],
  );

  return (
    <section className={s.ledgerPage} aria-label="Market">
      <div
        className={s.toolbar}
        role="toolbar"
        aria-label="Market controls"
        aria-controls="market-listings-grid"
      >
        {ready && operation?.kind === "buy" && operation.stage.kind === "unconfirmed" && !isBuyUnconfirmed && (
          <ActionButton onClick={ready.checkStatus} disabled={operation.stage.isChecking}>
            Check purchase status
          </ActionButton>
        )}
        <div className={s.search}>
          <TextField
            type="search"
            label="Search market"
            placeholder="Search cards and products…"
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
            <SortSelector
              label="Sort listings"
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
            Create listing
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

      {showSkeleton ? (
        <SplitStageSkeleton
          label="Loading listings"
          variant="dense"
          gridId="market-listings-grid"
        />
      ) : (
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
            <>
              <div
                className={s.productGrid}
                role="region"
                aria-label="Marketplace listings"
              >
                {pagedShown.map((listing, index) => {
                  const isSelected = !isCompact && listing.id === selected?.id;
                  const unitPrice = listingUnitPrice(listing);
                  const topBid = listing.assetId
                    ? (buyOrdersByAsset.get(listing.assetId)?.[0] ?? null)
                    : null;
                  return (
                    <ListingGridTile
                      key={listing.id}
                      listing={listing}
                      index={index}
                      isSelected={isSelected}
                      unitPrice={unitPrice}
                      topBid={topBid}
                      otherCopies={otherCopiesOf(listing)}
                      onSelect={() => {
                        select(listing.id);
                        if (isCompact) setIsInspecting(true);
                      }}
                    />
                  );
                })}
              {ready?.isAppending && (
                <EmblemLoader label="Loading more listings" size="sm" />
              )}
              </div>
              {hasMoreListings && (
                <div
                  ref={sentinelRef}
                  aria-hidden="true"
                  style={{ height: 1 }}
                />
              )}
            </>
          ) : (
            <StageEmpty>
              {source.status === "signed-out" ||
                source.status === "unregistered" ? (
                <EmptyState {...GAP_COPY[source.status]} />
              ) : source.status === "unavailable" || ready?.isUnread ? null : isEmptyMarket ? (
                <EmptyState
                  illustration="market"
                  title="No listings yet"
                  {...(ready?.canTrade
                    ? {
                        action: (
                          <ActionButton
                            treatment="compact-form"
                            onClick={() => setIsCreating(true)}
                          >
                            Create listing
                          </ActionButton>
                        ),
                      }
                    : {})}
                />
              ) : (
                <EmptyState
                  title="No matching listings"
                  {...(count > 0 || query.search.trim().length > 0
                    ? {
                        action: (
                          <ActionButton
                            treatment="compact-form"
                            onClick={() => {
                              update({
                                search: "",
                                kind: "all",
                                format: null,
                                sets: [],
                                colors: [],
                                colorless: false,
                                types: [],
                                rarities: [],
                                manaMin: null,
                                manaMax: null,
                                finish: "any",
                                includeUniversesBeyond: true,
                                priceMin: null,
                                priceMax: null,
                              });
                            }}
                          >
                            {count > 0 && query.search.trim().length > 0
                              ? "Clear search and filters"
                              : count > 0
                                ? "Clear filters"
                                : "Clear search"}
                          </ActionButton>
                        ),
                      }
                    : {})}
                />
              )}
            </StageEmpty>
          )}
        </div>

        {showDesktopInspector && (
          <InspectorStage
            label="Selected listing"
            backdropArtUrl={selectedArtUrl}
            selectionKey={selected.id}
            covered={isFilterOpen}
          >
            {inspector}
          </InspectorStage>
        )}
      </div>
      )}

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
          open={isInspecting}
          title={listingName(selected.item)}
          onClose={() => setIsInspecting(false)}
        >
          {inspector}
        </Dialog>
      )}

      {ready && (
        <>
          {(isCreating || operation?.kind === "create") && (
            <CreateListingDialog
              open
              assets={ready.assets}
              buyTargets={buyOrderTargets}
              balance={ready.balance}
              topBidByAsset={topBidByAsset}
              lowestAskByAsset={lowestAskByAsset}
              operation={operation}
              canTrade={ready.canTrade}
              tradeRestricted={tradeRestricted}
              activeListingCount={activeListingCount}
              onCreate={ready.create}
              {...(ready.placeBuyOrder
                ? {
                    onPlaceBuyOrder: async (input) => {
                      const res = await ready.placeBuyOrder!(input);
                      if (res.ok) {
                        setOrderNotice(
                          `Bid placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} ¤).`,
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
          )}
          {ready.placeBuyOrder && (
            <BuyOrderDialog
              open={isPlacingOrder}
              targets={buyOrderTargets}
              initialAssetId={selected?.assetId ?? null}
              balance={ready.balance}
              lowestAsk={selectedUnitPrice}
              highestBid={highestBid?.unitPriceCoins ?? null}
              tradeRestricted={tradeRestricted}
              onPlace={async (input) => {
                const res = await ready.placeBuyOrder!(input);
                if (res.ok) {
                  setOrderNotice(
                    `Bid placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} ¤).`,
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
                    `Sold ${qty} × ${listingName(order.item)} for ${payout.toLocaleString("en-US")} ¤.`,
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
    </section>
  );
}
