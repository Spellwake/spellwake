import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { parseAsString, parseAsStringLiteral, useQueryStates } from "nuqs";
import { motion } from "motion/react";
import { SealedProduct3D } from "@spellwake/sealed-products";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { ProductTypeSelector } from "../../components/ProductTypeSelector";
import { SetBadge } from "../../components/SetBadge";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  FeedbackMessages,
  SelectMenu,
  SplitStageBackdrop,
  SupplyIcon,
  TextField,
} from "@spellwake/ui";
import {
  AVAILABILITY_LABELS,
  BALLOT_LIMIT,
  MAX_QUANTITY,
  PRODUCT_CATEGORY_LABELS,
  SUPPLY_SORT_LABELS,
  ballotDates,
  boughtMessage,
  dropQuarterLabel,
  matchTiles,
  shortDate,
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
import { motionLanguage as motionLang } from "../../lib/motion";
import {
  buildSealedProductSkin,
  SealedProductStill,
} from "../packs/SealedProductStill";
import { useSetShowcaseArt, useSetSymbol } from "../packs/pack-assets";
import { COIN } from "./ListingDialogs";
import { VoteDialog } from "./VoteDialog";
import { useArrival } from "../../lib/arrival";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import * as m from "./market.css";
import * as s from "./supply.css";

type ProductTile = Extract<SupplyTile, { kind: "product" }>;

const AVAILABILITIES = Object.keys(AVAILABILITY_LABELS) as Availability[];
const CATEGORIES = Object.keys(PRODUCT_CATEGORY_LABELS) as ProductCategory[];
const SORTS = Object.keys(SUPPLY_SORT_LABELS) as SupplySort[];

const GAP_COPY = {
  "signed-out": {
    title: "Sign in to buy packs",
    description: "Sealed products you buy belong to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start collecting.",
  },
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
  if (tile.productLine && PRODUCT_FIRST_LINES.has(tile.productLine)) {
    const specific = tile.product
      .replace(/^Commander\s+Deck\s*[-–:]\s*/i, "")
      .replace(/^Deck\s*[-–:]\s*/i, "")
      .trim();
    return {
      primary: specific || tile.fullName,
      secondary: tile.setName,
    };
  }
  return {
    primary: tile.setName,
    secondary: tile.product,
  };
}

const queryParsers = {
  q: parseAsString.withDefault(""),
  availability: parseAsStringLiteral(AVAILABILITIES).withDefault("all"),
  category: parseAsStringLiteral(CATEGORIES).withDefault("all"),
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

function Tile({
  tile,
  selected,
  onSelect,
}: {
  tile: SupplyTile;
  selected: boolean;
  onSelect: () => void;
}): ReactElement {
  const availability = tileAvailability(tile);
  const isSoldOut = availability === "sold-out";

  if (tile.kind === "set") {
    return (
      <li className={s.tile} data-kind="set" data-sold-out="true">
        <SoldOutSetStage setCode={tile.setCode} setName={tile.setName} />
        <div className={s.copy}>
          <h3 className={s.name} title={tile.setName}>
            {tile.setName}
          </h3>
          <div className={s.metaRow}>
            <span className={s.product}>Archive Set</span>
            <span className={s.remaining}>0 / 0</span>
          </div>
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
        onClick={onSelect}
        onPointerMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect();
          const nx = (event.clientX - rect.left) / rect.width - 0.5;
          const ny = (event.clientY - rect.top) / rect.height - 0.5;
          event.currentTarget.style.setProperty(
            "--sw-tilt-x",
            `${(-ny * 10).toFixed(2)}deg`,
          );
          event.currentTarget.style.setProperty(
            "--sw-tilt-y",
            `${(nx * 12).toFixed(2)}deg`,
          );
          event.currentTarget.style.setProperty("--sw-tilt-scale", "1.04");
        }}
        onPointerLeave={(event) => {
          event.currentTarget.style.setProperty("--sw-tilt-x", "0deg");
          event.currentTarget.style.setProperty("--sw-tilt-y", "0deg");
          event.currentTarget.style.setProperty("--sw-tilt-scale", "1");
        }}
      >
        <span className={s.stageBox} aria-hidden="true">
          <SealedProductStill
            className={s.stageMedia}
            setCode={tile.setCode ?? "MTG"}
            setName={tile.setName}
            title={tile.fullName}
            productLine={tile.productLine ?? "play_booster"}
            modelKind={tile.physicalModelKind ?? "booster_pack"}
            artUrl={tile.keyArtUrl ?? null}
            soldOut={isSoldOut}
          />
        </span>
        <span className={s.copy}>
          <span className={s.name} title={primary}>
            {primary}
          </span>
          <span className={s.metaRow}>
            <span className={s.product} title={secondary}>
              {secondary}
            </span>
            <span className={s.remaining}>{countText}</span>
          </span>
          <span className={s.footerRow}>
            <span className={s.price}>
              {!isSoldOut && priceValue !== null ? (
                <CoinAmount amount={priceValue} iconSrc={COIN} unit="/ ea" />
              ) : (
                "—"
              )}
            </span>
            {isSoldOut && <span className={s.remaining}>Sold out</span>}
          </span>
        </span>
      </button>
    </li>
  );
}

/**
 * Unified right-side (desktop) / Vaul drawer (mobile) Supply inspector.
 * Matches Market's inspector layout: 3D product stage over full-panel art backdrop,
 * live stock bar & percentage, inline quantity stepper (capped at 20), and direct Buy.
 */
function SupplyInspector({
  product,
  source,
}: {
  product: ProductTile;
  source: ReadySupply;
}): ReactElement {
  const purchase =
    source.purchase && source.purchase.tileId === product.id
      ? source.purchase
      : null;
  const [qty, setQty] = useState(1);

  useEffect(() => {
    setQty(purchase?.quantity ?? 1);
  }, [product.id, purchase?.quantity]);

  const symbol = useSetSymbol(product.setCode ?? null, product.setName);
  const showcase = useSetShowcaseArt(product.setCode ?? null, true);
  const canDirectPackBuy = Boolean(product.recipeId);
  const { quoteFor } = source;

  useEffect(() => {
    quoteFor(canDirectPackBuy ? product.id : null, qty);
  }, [product.id, qty, quoteFor, canDirectPackBuy]);

  const quote =
    canDirectPackBuy && source.quote && source.quote.tileId === product.id
      ? source.quote
      : null;
  const fallbackPoolTerms: QuoteTerms | null =
    !canDirectPackBuy && product.quote
      ? {
          ...product.quote,
          quantity: qty,
          total:
            product.quote.total !== null ? product.quote.total * qty : null,
          totalText:
            product.quote.total !== null
              ? String(product.quote.total * qty)
              : null,
        }
      : null;
  const terms: QuoteTerms | null = purchase
    ? purchase.terms
    : quote?.state === "ready" && quote.quantity === qty
      ? quote.terms
      : fallbackPoolTerms;

  const quarterRemaining = terms?.remaining ?? product.quote?.remaining ?? null;
  const remaining =
    terms?.availableNow ??
    product.quote?.availableNow ??
    quarterRemaining;
  const totalCapacity =
    terms?.totalCapacity ??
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
  const isLoading = !purchase && quote?.state === "loading";
  const failed = !purchase && quote?.state === "failed";
  const shortOfCoins =
    terms?.total != null &&
    source.balance !== null &&
    terms.total > source.balance;
  const unitPrice =
    terms?.total != null && activeQty > 0
      ? Math.round(terms.total / activeQty)
      : (product.quote?.total ?? null);

  const remainingLabel =
    remaining === null
      ? "Checking availability…"
      : `${remaining.toLocaleString()} remaining`;
  const totalLabel =
    remaining !== null && totalCapacity !== null && totalCapacity > 0
      ? `/ ${totalCapacity.toLocaleString()} total`
      : null;

  const reason = isUnconfirmed
    ? "Purchase not confirmed."
    : stage?.kind === "rejected"
      ? stage.message
      : failed
        ? "Couldn’t load price."
        : soldOut && isWaveGated
          ? "This monthly wave is sold out; next wave unlocks soon."
          : shortOfCoins
            ? "Not enough available coins."
            : !source.canBuy
              ? "Buying is unavailable."
              : null;

  const buyDisabled =
    !isUnconfirmed &&
    (soldOut ||
      isLoading ||
      failed ||
      !terms ||
      terms.total === null ||
      shortOfCoins ||
      !source.canBuy ||
      isPending);

  return (
    <div className={m.inspectorBody}>
      <div className={m.inspectorArtStage}>
        <div className={m.inspectorArtFrame}>
          <SealedProduct3D
            kind={product.physicalModelKind ?? "booster_pack"}
            skin={buildSealedProductSkin({
              setCode: product.setCode ?? "MTG",
              setName: product.setName,
              title: product.fullName,
              productLine: product.productLine ?? "play_booster",
              symbolUrl: symbol.url,
              artUrl: product.keyArtUrl ?? showcase.artUrl,
              secondaryArtUrl: showcase.secondaryArtUrl,
              commanderCardUrl: showcase.commanderCardUrl,
              dropCardUrls: showcase.dropCardUrls,
            })}
            size={240}
            interactive
          />
        </div>
      </div>

      <div className={m.inspectorHeader}>
        <p className={m.inspectorEyebrow}>
          <SetBadge
            setCode={product.setCode}
            setName={product.setName}
            variant="full"
            size="sm"
          />
        </p>
        <h2 className={m.inspectorTitle}>{product.fullName}</h2>
      </div>

      <div className={m.bidAskCard}>
        <div className={m.bidAskHead}>
          <span className={m.bidAskLabel}>Buy now</span>
          <span className={m.bidAskSubStack}>
            <span className={m.bidAskSub}>{remainingLabel}</span>
            {totalLabel && <span className={m.bidAskMore}>{totalLabel}</span>}
          </span>
        </div>

        <div className={m.bidAskPrice}>
          {unitPrice !== null ? (
            <CoinAmount amount={unitPrice} iconSrc={COIN} unit="/ ea" />
          ) : (
            <span>—</span>
          )}
        </div>

        {!soldOut && (
          <div
            className={m.qtyStepper}
            role="group"
            aria-label="Select quantity"
          >
            <span className={m.specLabel}>Quantity</span>
            <div className={m.qtyControls}>
              <button
                type="button"
                className={m.qtyBtn}
                aria-label="Decrease quantity"
                disabled={isFrozen || activeQty <= 1}
                onClick={() => setQty((q) => Math.max(1, q - 1))}
              >
                −
              </button>
              <span className={m.qtyValue}>{activeQty.toLocaleString()}</span>
              <button
                type="button"
                className={m.qtyBtn}
                aria-label="Increase quantity"
                disabled={isFrozen || activeQty >= ceiling}
                onClick={() => setQty((q) => Math.min(ceiling, q + 1))}
              >
                +
              </button>
              <button
                type="button"
                className={m.qtyMaxBtn}
                disabled={isFrozen || activeQty === ceiling}
                onClick={() => setQty(ceiling)}
              >
                Max
              </button>
            </div>
          </div>
        )}

        <button
          type="button"
          className={m.inspectorAction}
          disabled={buyDisabled}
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
            "Buying…"
          ) : isUnconfirmed ? (
            "Check status"
          ) : soldOut ? (
            "Sold out"
          ) : terms?.total != null ? (
            <>
              {`Buy ${activeQty.toLocaleString()} for ${terms.total.toLocaleString()}`}
              <img className={m.inlineCoinBtn} src={COIN} alt="" />
            </>
          ) : (
            "Buy"
          )}
        </button>

        {reason && (
          <p className={m.buyAlert} role="alert">
            {reason}
          </p>
        )}
      </div>
    </div>
  );
}

/**
 * Market Supply: consolidated split-pane product gallery + full-backdrop right
 * inspector (desktop) and Vaul bottom drawer (tablet/mobile), matching Market.
 */
export function SupplyPage({ source }: { source: SupplySource }): ReactElement {
  const [params, setParams] = useQueryStates(queryParsers);
  const isCompact = useShellLayout() === "compact";
  const [isInspecting, setIsInspecting] = useState(false);
  const [isVoting, setIsVoting] = useState(false);
  const [visibleLimit, setVisibleLimit] = useState(32);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const galleryScrollRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(
    galleryScrollRef,
    `${params.q}|${params.category}|${params.sort}|${params.availability}`,
  );
  const voteButton = useRef<HTMLButtonElement>(null);
  const ready = source.status === "ready" ? source : null;

  const deferredSearch = useDeferredValue(params.q);
  const shown = useMemo(
    () =>
      ready
        ? sortTiles(
            matchTiles(
              ready.tiles,
              deferredSearch,
              params.availability,
              params.category,
            ),
            params.sort,
          )
        : [],
    [ready, deferredSearch, params.availability, params.category, params.sort],
  );
  useEffect(() => {
    setVisibleLimit(24);
  }, [params.q, params.availability, params.category, params.sort]);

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
      { rootMargin: "420px 0px" },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMoreTiles, shown.length]);

  const pagedShown = useMemo(
    () => shown.slice(0, visibleLimit),
    [shown, visibleLimit],
  );

  const arrival = useArrival(shown.length > 0);

  const selectedProduct: ProductTile | null = useMemo(() => {
    const purchaseTileId = ready?.purchase?.tileId ?? null;
    const targetId = purchaseTileId ?? params.product;
    if (targetId) {
      const exact = shown.find(
        (tile): tile is ProductTile =>
          tile.kind === "product" && tile.id === targetId,
      );
      if (exact) return exact;
    }
    return (
      shown.find((tile): tile is ProductTile => tile.kind === "product") ?? null
    );
  }, [ready?.purchase?.tileId, params.product, shown]);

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
      ? [{ id: "read", text: ready.failure, onDismiss: ready.dismissFailure }]
      : []),
    ...(completed && ready
      ? [
          {
            id: "done",
            tone: "success" as const,
            text:
              completed.kind === "bought"
                ? boughtMessage(completed.setName, completed.quantity)
                : "Vote saved.",
            onDismiss: ready.dismissCompleted,
          },
        ]
      : []),
  ];
  const hasVote =
    ballot?.status === "ready" && ballot.saved.length > 0 && ballot.isOpen;
  const showDesktopInspector =
    !isCompact && ready !== null && selectedProduct !== null;
  const selectedShowcase = useSetShowcaseArt(
    selectedProduct?.setCode ?? null,
    showDesktopInspector,
  );
  const showBanner = ready !== null;
  const fallbackDates = useMemo(() => {
    const dates = ballotDates(new Date());
    return {
      closes: shortDate(dates.closes),
      nextDrop: shortDate(dates.nextDrop),
    };
  }, []);
  const liveBallot = ballot?.status === "ready" ? ballot : null;
  const bannerCandidateCode =
    liveBallot?.candidates.find((c) => Boolean(c.code))?.code ?? null;
  const bannerShowcase = useSetShowcaseArt(
    bannerCandidateCode ?? selectedProduct?.setCode ?? "FDN",
    showBanner,
  );
  const bannerArtUrl =
    bannerShowcase.artUrl ??
    selectedProduct?.keyArtUrl ??
    selectedShowcase.artUrl ??
    null;
  const bannerNextDrop = liveBallot?.nextDrop ?? fallbackDates.nextDrop;
  const bannerCloses = liveBallot?.closes ?? fallbackDates.closes;
  const bannerQuarter = dropQuarterLabel(bannerNextDrop);
  const bannerBadgeText = liveBallot
    ? liveBallot.isOpen
      ? `Closes ${bannerCloses}`
      : liveBallot.results
        ? "Results published"
        : "Voting closed"
    : `Closes ${bannerCloses}`;

  return (
    <section className={s.page} aria-label="Supply" role="region">
      {showBanner && (
        <div className={s.banner}>
          {bannerArtUrl && (
            <img
              className={s.bannerBackdropArt}
              src={bannerArtUrl}
              alt=""
              aria-hidden="true"
            />
          )}
          <div className={s.bannerIconWrap} aria-hidden="true">
            <span className={s.bannerIconBadge}>
              <SupplyIcon className={s.bannerIcon} />
            </span>
          </div>
          <div className={s.bannerCopy}>
            <div className={s.bannerTitleRow}>
              <h2 className={s.bannerTitle}>
                {bannerQuarter
                  ? `${bannerQuarter} Supply Drop Vote`
                  : "Supply Drop Vote"}
              </h2>
              <span className={s.bannerBadge}>{bannerBadgeText}</span>
            </div>
            <p className={s.bannerDetail}>
              {hasVote && liveBallot
                ? `${liveBallot.saved.length} of ${BALLOT_LIMIT} selected`
                : `Vote for ${BALLOT_LIMIT} historical sets`}
              {" · "}Drops on {bannerNextDrop}
            </p>
          </div>
          <button
            ref={voteButton}
            type="button"
            className={`${m.primaryPill} ${s.bannerAction}`}
            aria-haspopup="dialog"
            disabled={!liveBallot}
            onClick={() => {
              if (liveBallot) setIsVoting(true);
            }}
          >
            {!liveBallot
              ? "Voting opens soon"
              : !liveBallot.isOpen
                ? liveBallot.results
                  ? "See results"
                  : "See your vote"
                : hasVote
                  ? "Edit vote"
                  : "Vote for next drop"}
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
            treatment="compact-form"
          />
        </div>
        <div className={s.filterControls}>
          <div className={s.productTypeSelect}>
            <ProductTypeSelector
              value={params.category}
              onValueChange={(value) =>
                void setParams({
                  category: value === "all" ? null : value,
                })
              }
              disabled={!ready}
            />
          </div>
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
          <div className={s.filterSelect}>
            <SelectMenu
              label="Availability"
              {...(params.availability === "all"
                ? { valuePrefix: "Availability: " }
                : {})}
              value={params.availability}
              options={AVAILABILITIES.map((value) => ({
                value,
                label: AVAILABILITY_LABELS[value],
              }))}
              onValueChange={(value) =>
                void setParams({
                  availability:
                    value === "all" ? null : (value as Availability),
                })
              }
              disabled={!ready}
            />
          </div>
        </div>
      </div>

      <div className={showDesktopInspector ? m.splitGrid : m.splitGridSolo}>
        <div ref={galleryScrollRef} className={s.galleryScroll}>
          {shown.length > 0 ? (
            <>
              <ul
                className={s.gallery}
                aria-label="Supply products"
                {...arrival.group}
              >
                {pagedShown.map((tile) => (
                  <Tile
                    key={tile.id}
                    tile={tile}
                    selected={
                      !isCompact &&
                      tile.kind === "product" &&
                      tile.id === selectedProduct?.id
                    }
                    onSelect={() => {
                      if (tile.kind !== "product") return;
                      void setParams(
                        { product: tile.id },
                        { history: "replace" },
                      );
                      if (isCompact) setIsInspecting(true);
                    }}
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
              {source.status === "loading" ||
              (ready?.isAppending && ready.tiles.length === 0) ? (
                <EmblemLoader label="Loading supply" />
              ) : source.status === "signed-out" ||
                source.status === "unregistered" ? (
                <EmptyState {...GAP_COPY[source.status]} />
              ) : source.status === "unavailable" ||
                ready?.isUnread ? null : ready && ready.tiles.length === 0 ? (
                <EmptyState title="No products available" />
              ) : (
                <EmptyState
                  title="No matching products"
                  action={
                    <ActionButton
                      treatment="compact-form"
                      onClick={() =>
                        void setParams({
                          q: null,
                          availability: null,
                          category: null,
                        })
                      }
                    >
                      Clear filters
                    </ActionButton>
                  }
                />
              )}
            </StageEmpty>
          )}
        </div>

        {showDesktopInspector && selectedProduct && ready && (
          <aside className={m.inspectorCard} aria-label="Selected product">
            <SplitStageBackdrop
              artUrl={selectedProduct.keyArtUrl ?? selectedShowcase.artUrl}
            />
            <motion.div
              key={selectedProduct.id}
              className={m.inspectorSettle}
              initial={{ opacity: 0, y: motionLang.travel / 3 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{
                duration: motionLang.duration.marker,
                ease: motionLang.ease.arrive,
              }}
            >
              <SupplyInspector product={selectedProduct} source={ready} />
            </motion.div>
          </aside>
        )}
      </div>

      {isCompact && ready && selectedProduct && (
        <Dialog
          open={isInspecting || ready.purchase !== null}
          title={selectedProduct.fullName}
          onClose={() => {
            ready.dismissPurchase();
            setIsInspecting(false);
          }}
        >
          <SupplyInspector product={selectedProduct} source={ready} />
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

      <FeedbackMessages
        label="Supply messages"
        presentation="toast"
        items={messages}
      />
    </section>
  );
}
