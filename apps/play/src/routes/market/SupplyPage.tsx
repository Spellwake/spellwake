import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import {
  parseAsBoolean,
  parseAsString,
  parseAsStringLiteral,
  useQueryStates,
} from "nuqs";
import { AnimatePresence } from "motion/react";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import {
  InspectorStage,
  SealedPreviewStage,
  SplitStageSkeleton,
  useSignalFoldReady,
} from "../../components/stage";
import { unifiedTileTilt } from "../cards/card-tilt";
import { ProductTypeSelector } from "../../components/ProductTypeSelector";
import { SetBadge } from "../../components/SetBadge";
import { stripLeadingSetName } from "../../data/sealed-product-name";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  FilterChip,
  FiltersButton,
  QuantityStepper,
  SelectMenu,
  SettingSwitch,
  TextField,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  Check,
  CheckToSlot,
  LoaderCircle,
} from "@spellwake/ui/icons";
import { FilterPanel } from "../cards/FilterPanel";
import * as cardsCss from "../cards/cards.css";
import {
  AVAILABILITY_LABELS,
  BALLOT_LIMIT,
  MAX_QUANTITY,
  PRODUCT_CATEGORY_LABELS,
  SUPPLY_SORT_LABELS,
  boughtMessage,
  matchTiles,
  sortTiles,
  tileAvailability,
  type Availability,
  type ProductCategory,
  type QuoteTerms,
  type ReadySupply,
  type SupplySort,
  type SupplySource,
  type SupplyTile,
} from "../../market/supply-sources";
import { useShellLayout } from "../../lib/display-scale";
import { SealedProductStill } from "../packs/SealedProductStill";
import { useSetShowcaseArt, useSetSymbol } from "../packs/pack-assets";
import { COIN, MarketInspector } from "./ListingDialogs";
import { BannerCursorTrail } from "./BannerCursorTrail";
import { VoteDialog } from "./VoteDialog";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import * as m from "./market.css";
import * as s from "./supply.css";

type ProductTile = Extract<SupplyTile, { kind: "product" }>;

const AVAILABILITIES = Object.keys(AVAILABILITY_LABELS) as Availability[];
const CATEGORIES = Object.keys(PRODUCT_CATEGORY_LABELS) as ProductCategory[];
const SORTS = Object.keys(SUPPLY_SORT_LABELS) as SupplySort[];

const GAP_COPY = {
  "signed-out": { title: "Sign in to buy packs" },
  unregistered: { title: "Finish creating your account" },
} as const;

const PRODUCT_FIRST_LINES = new Set([
  "commander_deck",
  "precon_deck",
  "starter_kit",
  "duel_deck",
  "box_set",
  "anthology_box",
  "secret_lair",
]);

function displayTitles(tile: ProductTile): {
  primary: string;
  secondary: string;
} {
  const shortProduct = stripLeadingSetName(tile.setName, tile.product);
  if (tile.productLine && PRODUCT_FIRST_LINES.has(tile.productLine)) {
    const specific = shortProduct
      .replace(/^Commander\s+Deck\s*[-–:]\s*/i, "")
      .replace(/^Deck\s*[-–:]\s*/i, "")
      .trim();
    return {
      primary: specific || stripLeadingSetName(tile.setName, tile.fullName),
      secondary: tile.setName,
    };
  }
  return {
    primary: tile.setName,
    secondary: shortProduct,
  };
}

const queryParsers = {
  q: parseAsString.withDefault(""),
  availability: parseAsStringLiteral(AVAILABILITIES).withDefault("all"),
  category: parseAsStringLiteral(CATEGORIES).withDefault("all"),
  ub: parseAsBoolean.withDefault(true),
  sort: parseAsStringLiteral(SORTS).withDefault("default"),
  product: parseAsString,
};

function SoldOutSetStage({
  setCode,
  setName,
}: {
  setCode: string | null;
  setName: string;
}): ReactElement {
  const symbol = useSetSymbol(setCode, setName);
  return (
    <div className={s.stageBox} aria-hidden="true">
      {symbol.url ? (
        <span
          className={s.setFallbackSymbol}
          style={{
            maskImage: `url("${symbol.url}")`,
            WebkitMaskImage: `url("${symbol.url}")`,
          }}
        />
      ) : (
        <span className={s.setFallbackCode}>
          {setCode ?? setName.slice(0, 3).toUpperCase()}
        </span>
      )}
    </div>
  );
}

const Tile = memo(function Tile({
  tile,
  selected,
  eager = false,
  onSelect,
  onStillReady,
}: {
  tile: SupplyTile;
  selected: boolean;
  eager?: boolean;
  onSelect: (tileId: string) => void;
  onStillReady?: ((tileId: string) => void) | undefined;
}): ReactElement {
  const mediaRef = useRef<HTMLSpanElement>(null);
  const availability = tileAvailability(tile);
  const isSoldOut = availability === "sold-out";
  const handleStillReady = useMemo(
    () => (onStillReady ? () => onStillReady(tile.id) : undefined),
    [onStillReady, tile.id],
  );

  if (tile.kind === "set") {
    return (
      <li className={s.tile} data-kind="set" data-sold-out="true">
        <SoldOutSetStage setCode={tile.setCode} setName={tile.setName} />
        <div className={s.copy}>
          <h3 className={s.name}>{tile.setName}</h3>
          <span className={s.product}>Archive set</span>
          <div className={s.footerRow}>
            <span className={s.price}>—</span>
            <span className={s.remaining}>Sold out</span>
          </div>
        </div>
      </li>
    );
  }

  const unlocked = tile.quote?.availableNow ?? tile.quote?.remaining ?? 0;
  const totalCap =
    tile.quote?.totalCapacity ?? tile.quote?.remaining ?? unlocked;
  const countText =
    availability === "checking"
      ? "—"
      : `${unlocked.toLocaleString()} / ${totalCap.toLocaleString()}`;
  const priceValue = tile.quote?.total ?? null;
  const { primary, secondary } = displayTitles(tile);

  return (
    <li className={s.tileItem}>
      <button
        type="button"
        className={s.tile}
        data-kind="product"
        data-sold-out={isSoldOut ? "true" : "false"}
        data-selected={selected ? "true" : undefined}
        aria-pressed={selected}
        onClick={() => onSelect(tile.id)}
        {...unifiedTileTilt(mediaRef, { scale: 1.04 })}
      >
        <span className={s.stageBox} aria-hidden="true">
          <span ref={mediaRef} className={s.stageMedia}>
            <SealedProductStill
              setCode={tile.setCode ?? "MTG"}
              setName={tile.setName}
              title={tile.fullName}
              productLine={tile.productLine ?? "play_booster"}
              modelKind={tile.physicalModelKind ?? "booster_pack"}
              artUrl={tile.keyArtUrl ?? null}
              packCount={tile.packEquivalentUnits ?? null}
              soldOut={isSoldOut}
              eager={eager}
              onReady={handleStillReady}
            />
          </span>
        </span>
        <span className={s.copy}>
          <span className={s.name} title={primary}>
            {primary}
          </span>
          <span className={s.product} title={secondary}>
            {secondary}
          </span>
          <span className={s.footerRow}>
            <span className={s.price}>
              {!isSoldOut && priceValue !== null ? (
                <CoinAmount amount={priceValue} iconSrc={COIN} unit="/ ea" />
              ) : (
                "—"
              )}
            </span>
            <span className={s.remaining}>
              {isSoldOut ? "Sold out" : countText}
            </span>
          </span>
        </span>
      </button>
    </li>
  );
});

/**
 * The Supply inspector, beside the gallery on desktop and in a sheet on mobile:
 * the 3D product in its chamber, then live stock, quantity (capped at 20) and Buy.
 */
function SupplyInspector({
  product,
  source,
  artUrl,
}: {
  product: ProductTile;
  source: ReadySupply;
  artUrl: string | null;
}): ReactElement {
  const purchase =
    source.purchase && source.purchase.tileId === product.id
      ? source.purchase
      : null;
  const [qty, setQty] = useState(1);

  useEffect(() => {
    setQty(purchase?.quantity ?? 1);
  }, [product.id, purchase?.quantity]);

  const { quoteFor } = source;

  useEffect(() => {
    quoteFor(product.id, qty);
  }, [product.id, qty, quoteFor]);

  const quote =
    source.quote && source.quote.tileId === product.id ? source.quote : null;
  const fallbackPoolTerms: QuoteTerms | null =
    qty === 1 && product.quote ? product.quote : null;
  const terms: QuoteTerms | null = purchase
    ? purchase.terms
    : quote?.state === "ready" && quote.quantity === qty
      ? quote.terms
      : fallbackPoolTerms;
  // Keep previous quote terms as a smooth visual reference while a new quantity quote resolves.
  const referenceTerms: QuoteTerms | null =
    terms ?? quote?.terms ?? product.quote ?? null;

  const quarterRemaining =
    referenceTerms?.remaining ?? product.quote?.remaining ?? null;
  const remaining =
    referenceTerms?.availableNow ??
    product.quote?.availableNow ??
    quarterRemaining;
  const totalCapacity =
    referenceTerms?.totalCapacity ??
    product.quote?.totalCapacity ??
    quarterRemaining ??
    remaining;
  const isWaveGated =
    remaining !== null &&
    quarterRemaining !== null &&
    remaining < quarterRemaining;
  const ceiling = Math.max(
    1,
    Math.min(MAX_QUANTITY, remaining ?? MAX_QUANTITY),
  );
  const activeQty = Math.max(1, Math.min(ceiling, qty));
  const stage = purchase?.stage ?? null;
  const isUnconfirmed = stage?.kind === "unconfirmed";
  const isPending =
    stage?.kind === "pending" || (isUnconfirmed && stage.isChecking);
  const isFrozen = stage?.kind === "pending" || isUnconfirmed;
  const soldOut = remaining === 0;
  const isQuoting =
    !purchase && !soldOut && terms === null && quote?.state !== "failed";
  const failed = !purchase && quote?.state === "failed";
  const unitPrice =
    terms?.total != null && activeQty > 0
      ? Math.round(terms.total / activeQty)
      : referenceTerms?.total != null && referenceTerms.quantity > 0
        ? Math.round(referenceTerms.total / referenceTerms.quantity)
        : (product.quote?.total ?? null);
  const displayTotal =
    terms?.total ?? (unitPrice !== null ? unitPrice * activeQty : null);
  const shortOfCoins =
    displayTotal != null &&
    source.balance !== null &&
    displayTotal > source.balance;

  const stockLabel =
    remaining === null
      ? "Checking availability…"
      : totalCapacity !== null && totalCapacity > 0
        ? `${remaining.toLocaleString()} of ${totalCapacity.toLocaleString()} left`
        : `${remaining.toLocaleString()} left`;
  const title = stripLeadingSetName(product.setName, product.fullName);

  const reason =
    soldOut && isWaveGated
      ? "This monthly wave is sold out; next wave unlocks soon."
      : !source.canBuy
        ? "Buying is unavailable."
        : null;

  useToastFeedback([
    ...(failed
      ? [
          {
            id: `supply-price-${product.id}`,
            tone: "error" as const,
            text: "Couldn’t load price.",
          },
        ]
      : []),
    ...(reason
      ? [
          {
            id: `supply-unavailable-${product.id}-${reason}`,
            tone: (!source.canBuy ? "error" : "default") as "error" | "default",
            text: reason,
          },
        ]
      : []),
  ]);

  const buyDisabled =
    !isUnconfirmed &&
    (soldOut ||
      failed ||
      displayTotal === null ||
      shortOfCoins ||
      !source.canBuy ||
      isPending);

  return (
    <MarketInspector
      artUrl={artUrl}
      title={title}
      longTitle={title.length > 24}
      meta={
        <SetBadge
          setCode={product.setCode}
          setName={product.setName}
          variant="full"
          size="sm"
        />
      }
      art={
        <SealedPreviewStage
          setCode={product.setCode ?? "MTG"}
          setName={product.setName}
          title={product.fullName}
          productLine={product.productLine ?? "play_booster"}
          modelKind={product.physicalModelKind ?? "booster_pack"}
          artUrl={product.keyArtUrl ?? null}
          packCount={product.packEquivalentUnits ?? null}
        />
      }
    >
      <section className={m.tradeSection} aria-label="Buy now">
        <div className={m.tradeHead}>
          <div className={m.tradeCopy}>
            <span className={m.tradeLabel}>Buy now</span>
            <span className={m.tradeSub}>{stockLabel}</span>
          </div>
          <span className={m.tradePrice}>
            {unitPrice !== null ? (
              <CoinAmount amount={unitPrice} iconSrc={COIN} unit="/ ea" />
            ) : (
              <span>—</span>
            )}
          </span>
        </div>

        {!soldOut && (
          <QuantityStepper
            label="Quantity"
            ariaLabel="Quantity"
            decreaseLabel="Decrease quantity"
            increaseLabel="Increase quantity"
            value={activeQty}
            min={1}
            max={ceiling}
            showMax
            disabled={isFrozen}
            onChange={(next) => {
              setQty(next);
              quoteFor(product.id, next);
            }}
          />
        )}

        <button
          type="button"
          className={m.inspectorAction}
          disabled={buyDisabled}
          aria-busy={isQuoting || undefined}
          onClick={() => {
            if (isUnconfirmed) {
              source.checkPurchase();
              return;
            }
            if (stage?.kind === "rejected") {
              source.dismissPurchase();
            }
            if (terms && terms.total !== null) {
              source.buy(product.id, activeQty, terms);
            }
          }}
        >
          {isPending ? (
            <LoaderCircle className={m.buttonSpinner} aria-label="Buying" />
          ) : isUnconfirmed ? (
            "Check status"
          ) : soldOut ? (
            "Sold out"
          ) : displayTotal != null ? (
            <>
              {`Buy ${activeQty.toLocaleString()} for ${displayTotal.toLocaleString()}`}
              <img className={m.inlineCoinBtn} src={COIN} alt="" />
            </>
          ) : (
            "Buy"
          )}
        </button>
      </section>
    </MarketInspector>
  );
}

/** Market Supply: the vote banner and product gallery beside Market's inspector. */
export function SupplyPage({ source }: { source: SupplySource }): ReactElement {
  const filterId = useId();
  const [params, setParams] = useQueryStates(queryParsers);
  const isCompact = useShellLayout() === "compact";
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [isVoting, setIsVoting] = useState(false);
  const [visibleLimit, setVisibleLimit] = useState(32);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const galleryScrollRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(
    galleryScrollRef,
    `${params.q}|${params.category}|${params.sort}|${params.availability}|${params.ub}`,
  );
  const bannerRef = useRef<HTMLDivElement>(null);
  const voteButton = useRef<HTMLButtonElement>(null);
  const ready = source.status === "ready" ? source : null;

  const deferredSearch = useDeferredValue(params.q);
  const readyTiles = ready?.tiles ?? null;
  const shown = useMemo(
    () =>
      readyTiles
        ? sortTiles(
            matchTiles(
              readyTiles,
              deferredSearch,
              params.availability,
              params.category,
              params.ub,
            ),
            params.sort,
          )
        : [],
    [
      readyTiles,
      deferredSearch,
      params.availability,
      params.category,
      params.ub,
      params.sort,
    ],
  );
  useEffect(() => {
    setVisibleLimit(24);
  }, [params.q, params.availability, params.category, params.ub, params.sort]);

  const resetFilters = (): void => {
    void setParams({
      availability: null,
      category: null,
      ub: null,
    });
  };
  const clearSearchAndFilters = (): void => {
    void setParams({
      q: null,
      availability: null,
      category: null,
      ub: null,
    });
  };

  const filterCount =
    (params.category !== "all" ? 1 : 0) +
    (params.availability !== "all" ? 1 : 0) +
    (!params.ub ? 1 : 0);
  const hasSearch = params.q.trim().length > 0;
  const chips: { key: string; label: string; remove: () => void }[] = [
    ...(!params.ub
      ? [
          {
            key: "ub",
            label: "No Universes Beyond",
            remove: () => void setParams({ ub: null }),
          },
        ]
      : []),
    ...(params.category !== "all"
      ? [
          {
            key: "category",
            label: PRODUCT_CATEGORY_LABELS[params.category],
            remove: () => void setParams({ category: null }),
          },
        ]
      : []),
    ...(params.availability !== "all"
      ? [
          {
            key: "availability",
            label: AVAILABILITY_LABELS[params.availability],
            remove: () => void setParams({ availability: null }),
          },
        ]
      : []),
  ];

  const filters = ready ? (
    <>
      <section
        className={cardsCss.facet}
        aria-labelledby={`${filterId}-category`}
      >
        <h3 className={cardsCss.facetLabel} id={`${filterId}-category`}>
          Product type
        </h3>
        <div>
          <ProductTypeSelector
            value={params.category}
            onValueChange={(value) =>
              void setParams({
                category: value === "all" ? null : value,
              })
            }
          />
        </div>
      </section>
      <section
        className={cardsCss.facet}
        aria-labelledby={`${filterId}-availability`}
      >
        <h3 className={cardsCss.facetLabel} id={`${filterId}-availability`}>
          Availability
        </h3>
        <div>
          <SelectMenu
            label="Availability"
            value={params.availability}
            options={AVAILABILITIES.map((value) => ({
              value,
              label: AVAILABILITY_LABELS[value],
            }))}
            onValueChange={(value) =>
              void setParams({
                availability: value === "all" ? null : (value as Availability),
              })
            }
          />
        </div>
      </section>
      <section className={cardsCss.facet} aria-labelledby={`${filterId}-ub`}>
        <div className={cardsCss.facetSwitchRow}>
          <label
            className={cardsCss.facetSwitchLabel}
            id={`${filterId}-ub`}
            htmlFor={`${filterId}-ub-switch`}
          >
            Universes Beyond
          </label>
          <SettingSwitch
            id={`${filterId}-ub-switch`}
            label="Universes Beyond"
            checked={params.ub}
            onCheckedChange={(ub) => void setParams({ ub: ub ? null : false })}
          />
        </div>
      </section>
    </>
  ) : null;

  const hasMoreTiles = shown.length > visibleLimit;
  useEffect(() => {
    const sentinel = sentinelRef.current;
    if (!sentinel || !hasMoreTiles) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setVisibleLimit((limit) => Math.min(shown.length, limit + 32));
        }
      },
      { root: galleryScrollRef.current, rootMargin: "420px 0px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMoreTiles, shown.length, visibleLimit]);

  const pagedShown = useMemo(
    () => shown.slice(0, visibleLimit),
    [shown, visibleLimit],
  );

  const selectedProduct: ProductTile | null = useMemo(() => {
    const purchaseTileId =
      ready?.purchase && ready.purchase.stage.kind !== "rejected"
        ? ready.purchase.tileId
        : null;
    const targetId = purchaseTileId ?? params.product;
    if (targetId) {
      const exact = shown.find(
        (tile): tile is ProductTile =>
          tile.kind === "product" && tile.id === targetId,
      );
      if (exact) return exact;
      if (purchaseTileId) {
        return (
          ready?.tiles.find(
            (tile): tile is ProductTile =>
              tile.kind === "product" && tile.id === purchaseTileId,
          ) ?? null
        );
      }
    }
    return (
      shown.find((tile): tile is ProductTile => tile.kind === "product") ?? null
    );
  }, [ready?.purchase, ready?.tiles, params.product, shown]);

  const completed = ready?.completed ?? null;
  useEffect(() => {
    if (completed?.kind === "bought" && isCompact) setIsInspecting(false);
    if (completed?.kind === "voted") setIsVoting(false);
  }, [completed, isCompact]);

  const ballot = ready?.ballot ?? null;
  const isBallotHeld =
    ballot?.status === "ready" &&
    ballot.save !== null &&
    ballot.save.kind !== "rejected";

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
    ...(ready?.purchase &&
    (ready.purchase.stage.kind === "rejected" ||
      ready.purchase.stage.kind === "unconfirmed")
      ? [
          {
            id: `supply-buy-${ready.purchase.tileId}`,
            tone: "error" as const,
            text:
              ready.purchase.stage.kind === "rejected"
                ? ready.purchase.stage.message
                : "Purchase not confirmed.",
            onDismiss:
              ready.purchase.stage.kind === "rejected"
                ? ready.dismissPurchase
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
                ? completed.setName
                  ? boughtMessage(completed.setName, completed.quantity)
                  : `Purchased ${completed.quantity}x ${completed.quantity === 1 ? "pack" : "packs"}.`
                : "Vote saved.",
            onDismiss: ready.dismissCompleted,
          },
        ]
      : []),
  ];
  useToastFeedback(messages);
  const hasVote =
    ballot?.status === "ready" && ballot.saved.length > 0 && ballot.isOpen;
  const hasOrphanedUnconfirmedPurchase =
    ready?.purchase?.stage.kind === "unconfirmed" && selectedProduct === null;
  const showDesktopInspector =
    !isCompact &&
    ready !== null &&
    (selectedProduct !== null || hasOrphanedUnconfirmedPurchase);
  const selectedShowcase = useSetShowcaseArt(
    selectedProduct?.setCode ?? null,
    showDesktopInspector || isInspecting,
  );
  const selectedArtUrl =
    selectedProduct?.keyArtUrl ?? selectedShowcase.artUrl ?? null;
  const liveBallot = ballot?.status === "ready" ? ballot : null;
  const showBanner = ready !== null && liveBallot !== null;
  const bannerArtUrl = useMemo(() => {
    const withArt = ready?.tiles.find(
      (tile): tile is ProductTile =>
        tile.kind === "product" && Boolean(tile.keyArtUrl),
    );
    return withArt?.keyArtUrl ?? selectedShowcase.artUrl ?? null;
  }, [ready?.tiles, selectedShowcase.artUrl]);
  const [bannerArtLoaded, setBannerArtLoaded] = useState(false);
  const bannerNextDrop = liveBallot?.nextDrop ?? null;
  const bannerCloses = liveBallot?.closes ?? null;
  const bannerSeason = liveBallot?.seasonLabel ?? null;
  const bannerBadgeText = liveBallot
    ? liveBallot.isOpen
      ? bannerCloses
        ? `Closes ${bannerCloses}`
        : null
      : liveBallot.results
        ? bannerNextDrop
          ? `Drops on ${bannerNextDrop}`
          : null
        : null
    : null;
  const canOpenBallot = Boolean(
    liveBallot && (liveBallot.isOpen || liveBallot.results != null),
  );

  const ballotStillLoading =
    source.status === "ready" && ballot?.status === "loading";
  const [ballotTimedOut, setBallotTimedOut] = useState(false);
  useEffect(() => {
    if (!ballotStillLoading) return;
    const timer = window.setTimeout(() => setBallotTimedOut(true), 1200);
    return () => window.clearTimeout(timer);
  }, [ballotStillLoading]);
  const waitForBallot = ballotStillLoading && !ballotTimedOut;

  const isDataLoading =
    waitForBallot ||
    (shown.length === 0 &&
      (source.status === "loading" ||
        (ready?.isAppending && ready.tiles.length === 0)));
  const firstFoldProductIds = useMemo(
    () =>
      pagedShown
        .slice(0, 6)
        .filter((tile) => tile.kind === "product")
        .map((tile) => tile.id),
    [pagedShown],
  );
  const [readyFoldIds, setReadyFoldIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const markStillReady = useCallback((id: string) => {
    setReadyFoldIds((prev) => {
      if (prev.has(id)) return prev;
      const next = new Set(prev);
      next.add(id);
      return next;
    });
  }, []);
  const readyFoldCount = useMemo(
    () =>
      firstFoldProductIds.reduce(
        (acc, id) => acc + (readyFoldIds.has(id) ? 1 : 0),
        0,
      ),
    [firstFoldProductIds, readyFoldIds],
  );
  const foldReady = useSignalFoldReady(
    firstFoldProductIds.length,
    readyFoldCount,
    !isDataLoading,
    3500,
  );
  const showSkeletonOverlay =
    !isDataLoading && firstFoldProductIds.length > 0 && !foldReady;

  const purchaseRef = useRef(ready?.purchase ?? null);
  purchaseRef.current = ready?.purchase ?? null;
  const dismissPurchaseRef = useRef(ready?.dismissPurchase);
  dismissPurchaseRef.current = ready?.dismissPurchase;
  const handleSelectTile = useCallback(
    (tileId: string) => {
      const currentPurchase = purchaseRef.current;
      if (
        currentPurchase?.stage.kind === "rejected" &&
        currentPurchase.tileId !== tileId
      ) {
        dismissPurchaseRef.current?.();
      }
      void setParams({ product: tileId }, { history: "replace" });
      if (isCompact) setIsInspecting(true);
    },
    [setParams, isCompact],
  );

  return (
    <section className={s.page} aria-label="Supply" role="region">
      {showBanner && liveBallot && (
        <div ref={bannerRef} className={s.banner}>
          {bannerArtUrl && (
            <img
              className={s.bannerBackdropArt}
              data-loaded={bannerArtLoaded ? "true" : "false"}
              src={bannerArtUrl}
              alt=""
              aria-hidden="true"
              onLoad={() => setBannerArtLoaded(true)}
            />
          )}
          <BannerCursorTrail
            hostRef={bannerRef}
            className={s.bannerTrailCanvas}
          />
          <div className={s.bannerIconWrap} aria-hidden="true">
            <span className={s.bannerIconBadge}>
              <CheckToSlot className={s.bannerIcon} />
            </span>
          </div>
          <div className={s.bannerCopy}>
            <div className={s.bannerTitleRow}>
              <h2 className={s.bannerTitle}>
                {liveBallot.results
                  ? bannerSeason
                    ? `${bannerSeason} Supply Drop`
                    : "Supply Drop"
                  : bannerSeason
                    ? `${bannerSeason} Supply Drop Vote`
                    : "Supply Drop Vote"}
              </h2>
              {bannerBadgeText && (
                <span className={s.bannerBadge}>{bannerBadgeText}</span>
              )}
            </div>
            <p className={s.bannerDetail}>
              {liveBallot.isOpen
                ? hasVote
                  ? `${liveBallot.saved.length} of ${BALLOT_LIMIT} sets chosen`
                  : `Vote for ${BALLOT_LIMIT} sets`
                : liveBallot.results
                  ? `${liveBallot.results.length} sets selected`
                  : liveBallot.saved.length > 0
                    ? `${liveBallot.saved.length} of ${BALLOT_LIMIT} sets chosen`
                    : "Tallying votes"}
              {!liveBallot.results && bannerNextDrop
                ? ` · Drops on ${bannerNextDrop}`
                : ""}
            </p>
          </div>
          <button
            ref={voteButton}
            type="button"
            className={`${m.primaryPill} ${s.bannerAction}`}
            aria-haspopup={canOpenBallot ? "dialog" : undefined}
            disabled={!canOpenBallot}
            onClick={() => {
              if (canOpenBallot) setIsVoting(true);
            }}
          >
            {hasVote && liveBallot.isOpen ? (
              <>
                <Check size={16} strokeWidth={2.5} aria-hidden="true" />
                <span>Voted</span>
              </>
            ) : !liveBallot.isOpen ? (
              liveBallot.results ? (
                "See results"
              ) : (
                "Voting closed"
              )
            ) : (
              "Vote for next drop"
            )}
          </button>
        </div>
      )}

      <div className={s.toolbar}>
        <div className={s.search}>
          <TextField
            type="search"
            label="Search sets and products"
            placeholder="Search sets and products…"
            value={params.q}
            onValueChange={(value) => void setParams({ q: value || null })}
            hideLabel
            treatment="toolbar"
          />
        </div>
        <FiltersButton
          ref={filtersButton}
          open={isFilterOpen}
          count={filterCount}
          disabled={!ready}
          onClick={() => setIsFilterOpen((open) => !open)}
        />
        <div className={s.filterControls}>
          <div className={s.filterSelect}>
            <SortSelector
              value={params.sort}
              options={SORTS.map((value) => ({
                value,
                label: SUPPLY_SORT_LABELS[value],
              }))}
              onValueChange={(value) =>
                void setParams({
                  sort: value === "default" ? null : value,
                })
              }
              disabled={!ready}
            />
          </div>
        </div>
      </div>

      {chips.length > 0 && (
        <div
          className={cardsCss.chips}
          aria-label="Active filters"
          role="group"
        >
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
            className={cardsCss.clearFilters}
            onClick={resetFilters}
          >
            Clear filters
          </button>
        </div>
      )}

      {isDataLoading ? (
        <SplitStageSkeleton label="Loading supply" variant="supply" />
      ) : (
        <div
          style={{
            position: "relative",
            flex: 1,
            minHeight: 0,
            display: "flex",
            flexDirection: "column",
          }}
        >
          {showSkeletonOverlay && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                zIndex: 2,
                display: "flex",
                flexDirection: "column",
              }}
            >
              <SplitStageSkeleton label="Loading supply" variant="supply" />
            </div>
          )}
          <div
            className={showDesktopInspector ? m.splitGrid : m.splitGridSolo}
            aria-hidden={showSkeletonOverlay || undefined}
            inert={showSkeletonOverlay || undefined}
            style={
              showSkeletonOverlay
                ? { opacity: 0, pointerEvents: "none" }
                : undefined
            }
          >
            <div ref={galleryScrollRef} className={s.galleryScroll}>
              {shown.length > 0 ? (
                <>
                  <ul className={s.gallery} aria-label="Supply products">
                    {pagedShown.map((tile, index) => (
                      <Tile
                        key={tile.id}
                        tile={tile}
                        eager={index < 12}
                        onStillReady={
                          index < 6 && tile.kind === "product" && !foldReady
                            ? markStillReady
                            : undefined
                        }
                        selected={
                          !isCompact &&
                          tile.kind === "product" &&
                          tile.id === selectedProduct?.id
                        }
                        onSelect={handleSelectTile}
                      />
                    ))}
                  </ul>
                  {(hasMoreTiles || ready?.isAppending) && (
                    <div ref={sentinelRef} className={s.appending}>
                      <EmblemLoader label="Loading more products" size="sm" />
                    </div>
                  )}
                </>
              ) : (
                <StageEmpty>
                  {source.status === "signed-out" ||
                  source.status === "unregistered" ? (
                    <EmptyState {...GAP_COPY[source.status]} />
                  ) : source.status ===
                    "unavailable" ? null : ready?.isUnread ? (
                    <EmptyState
                      title="Couldn’t load sets"
                      action={
                        ready.retry ? (
                          <ActionButton
                            treatment="compact-form"
                            onClick={ready.retry}
                          >
                            Retry
                          </ActionButton>
                        ) : undefined
                      }
                    />
                  ) : ready && ready.tiles.length === 0 ? (
                    <EmptyState title="No products available" />
                  ) : (
                    <EmptyState
                      title="No matching products"
                      action={
                        <ActionButton
                          treatment="compact-form"
                          onClick={clearSearchAndFilters}
                        >
                          {hasSearch && filterCount > 0
                            ? "Clear search and filters"
                            : filterCount > 0
                              ? "Clear filters"
                              : "Clear search"}
                        </ActionButton>
                      }
                    />
                  )}
                </StageEmpty>
              )}
            </div>

            {showDesktopInspector &&
              ready &&
              (selectedProduct || hasOrphanedUnconfirmedPurchase) && (
                <InspectorStage
                  className={m.inspectorStage}
                  label="Selected product"
                  selectionKey={
                    selectedProduct?.id ??
                    ready.purchase?.tileId ??
                    "pending-purchase"
                  }
                  covered={isFilterOpen}
                >
                  {selectedProduct ? (
                    <SupplyInspector
                      product={selectedProduct}
                      source={ready}
                      artUrl={selectedArtUrl}
                    />
                  ) : (
                    <div className={m.inspectorControls}>
                      <section className={m.tradeSection}>
                        <h2 className={m.inspectorTitle}>Pending purchase</h2>
                        <button
                          type="button"
                          className={m.inspectorAction}
                          disabled={
                            ready.purchase?.stage.kind === "unconfirmed" &&
                            ready.purchase.stage.isChecking
                          }
                          onClick={ready.checkPurchase}
                        >
                          Check status
                        </button>
                      </section>
                    </div>
                  )}
                </InspectorStage>
              )}
          </div>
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

      {isCompact &&
        ready &&
        (selectedProduct || hasOrphanedUnconfirmedPurchase) && (
          <Dialog
            open={isInspecting || ready.purchase !== null}
            title={selectedProduct?.fullName ?? "Pending purchase"}
            {...(selectedProduct
              ? { chrome: "bare" as const, className: m.inspectorSheet }
              : {})}
            onClose={() => {
              ready.dismissPurchase();
              setIsInspecting(false);
            }}
          >
            {selectedProduct ? (
              <SupplyInspector
                product={selectedProduct}
                source={ready}
                artUrl={selectedArtUrl}
              />
            ) : (
              <button
                type="button"
                className={m.inspectorAction}
                disabled={
                  ready.purchase?.stage.kind === "unconfirmed" &&
                  ready.purchase.stage.isChecking
                }
                onClick={ready.checkPurchase}
              >
                Check status
              </button>
            )}
          </Dialog>
        )}

      {ready?.ballot && (
        <VoteDialog
          open={isVoting || isBallotHeld}
          ballot={ready.ballot}
          onSave={ready.saveBallot}
          onCheck={ready.checkBallot}
          onClose={() => {
            ready.dismissBallot();
            setIsVoting(false);
          }}
          returnFocusRef={voteButton}
        />
      )}
    </section>
  );
}
