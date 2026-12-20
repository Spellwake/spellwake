import {
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { formatCoinText } from "../../lib/coin-text";
import { friendlyErrorMessage } from "../../lib/friendly-errors";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { ChevronLeft } from "@spellwake/ui/icons";
import {
  Dialog,
  EmptyState,
  QuantityStepper,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  displayListingName,
  listingName,
  marketplaceFeeCoins,
  readWhole,
  type ListableAsset,
  type ListingItem,
  type Operation,
} from "../../market/listing-sources";
import { useScryfallCatalogSearch } from "../../market/scryfall-catalog-search";
import { SetBadge } from "../../components/SetBadge";
import type { BuyOrderTarget } from "./BuyOrderDialog";
import {
  COIN,
  formatDisplayTreatment,
  formatQuantity,
  ListingArt,
  SplitShowcase,
} from "./ListingDialogs";
import * as s from "./market.css";

/**
 * Unified 3-step "+ New order" modal:
 * 1. Choose intent: side-by-side Sell / Buy boxes (minimal, X top-right only)
 * 2. Select product: Two-Tone Split Stage with live 3D preview & single-box search
 * 3. Set price & confirm: Two-Tone Split Stage with auto-cross hint, ledger,
 *    warm-ivory primary CTA, and quiet text-only Cancel.
 */
export function CreateListingDialog({
  open,
  assets,
  buyTargets = [],
  balance = null,
  topBidByAsset,
  lowestAskByAsset,
  operation,
  canTrade,
  tradeRestricted = false,
  activeListingCount = 0,
  onCreate,
  onPlaceBuyOrder,
  onCheck,
  onDismissRejection,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  /** Null while what you own is being read. */
  assets: readonly ListableAsset[] | null;
  buyTargets?: readonly BuyOrderTarget[];
  balance?: number | null;
  topBidByAsset?: ReadonlyMap<string, number>;
  lowestAskByAsset?: ReadonlyMap<string, number>;
  operation: Operation | null;
  canTrade: boolean;
  tradeRestricted?: boolean;
  activeListingCount?: number;
  onCreate: (assetId: string, quantity: number, total: number) => void;
  onPlaceBuyOrder?: (input: {
    assetId: string;
    quantity: number;
    unitPriceCoins: number;
  }) => Promise<{ ok: true; orderId: string } | { ok: false; message: string }>;
  onCheck: () => void;
  onDismissRejection: () => void;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const canBuyOrder = Boolean(onPlaceBuyOrder);
  const [mode, setMode] = useState<"sell" | "buy">("sell");
  const [stage, setStage] = useState<"intent" | "pick" | "terms">(() =>
    canBuyOrder ? "intent" : "pick",
  );
  const [query, setQuery] = useState("");
  const deferredQuery = useDeferredValue(query);
  const listKey = `${mode}|${deferredQuery}`;
  const pickerListRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(pickerListRef, listKey);
  const [pageState, setPageState] = useState<{
    key: string;
    sell: number;
    buy: number;
  }>({ key: listKey, sell: 32, buy: 32 });
  const visibleSellCount = pageState.key === listKey ? pageState.sell : 32;
  const visibleBuyCount = pageState.key === listKey ? pageState.buy : 32;
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [unitPrice, setUnitPrice] = useState("");
  const [touched, setTouched] = useState(false);
  const [buyPending, setBuyPending] = useState(false);

  useEffect(() => {
    if (!open) return;
    setMode("sell");
    setStage(canBuyOrder ? "intent" : "pick");
    setQuery("");
    setPageState({ key: "sell|", sell: 32, buy: 32 });
    setChosenId(null);
    setQuantity(1);
    setUnitPrice("");
    setTouched(false);
    setBuyPending(false);
  }, [open, canBuyOrder]);

  const held = operation?.kind === "create" ? operation : null;
  const stageKind = held?.stage.kind ?? null;
  const isHolding =
    held !== null && (stageKind === "pending" || stageKind === "unconfirmed");
  useToastFeedback(
    open && (stageKind === "unconfirmed" || stageKind === "rejected")
      ? [
          {
            id: "create-listing-stage",
            tone: "error",
            text:
              held?.stage.kind === "rejected"
                ? held.stage.message
                : "Listing not confirmed.",
          },
        ]
      : [],
  );
  const isCheckingUnconfirmed =
    held?.stage.kind === "unconfirmed" && held.stage.isChecking;
  const isFrozen =
    stageKind === "pending" || stageKind === "unconfirmed" || buyPending;
  const isBusyClosing =
    stageKind === "pending" || isCheckingUnconfirmed || buyPending;
  const isUnconfirmed = stageKind === "unconfirmed";

  const listable = useMemo(
    () =>
      (assets ?? [])
        .filter((asset) => asset.available > 0)
        .sort((a, b) =>
          listingName(a.item).localeCompare(listingName(b.item)),
        ),
    [assets],
  );

  const needle = deferredQuery.trim().toLowerCase();

  const sampleCard = useMemo(
    () =>
      listable.find((a) => a.item.kind === "card" && a.item.faceUrl)?.item ??
      buyTargets.find((t) => t.item.kind === "card" && t.item.faceUrl)?.item ??
      null,
    [listable, buyTargets],
  );
  const samplePack = useMemo(
    () =>
      listable.find((a) => a.item.kind === "pack")?.item ??
      buyTargets.find((t) => t.item.kind === "pack")?.item ??
      null,
    [listable, buyTargets],
  );

  const tokens = needle.split(/\s+/).filter(Boolean);
  const matchesItem = (item: ListingItem): boolean => {
    if (tokens.length === 0) return true;
    const treatment =
      item.kind === "card"
        ? (formatDisplayTreatment(item.finish) ?? "")
        : "sealed pack";
    const haystack = [
      listingName(item),
      item.setName,
      item.setCode ?? "",
      treatment,
      treatment.toLowerCase().includes("borderless") ? "full art fullart" : "",
    ]
      .join(" ")
      .toLowerCase();
    return tokens.every((token) => haystack.includes(token));
  };

  const shownSell = useMemo(
    () => listable.filter((asset) => matchesItem(asset.item)),
    [listable, needle],
  );

  const catalogSearch = useScryfallCatalogSearch(
    query,
    open && !isHolding && mode === "buy",
  );

  const shownBuy = useMemo(() => {
    const localMatches = buyTargets.filter((target) =>
      matchesItem(target.item),
    );
    const seenKeys = new Set<string>();
    const combined: BuyOrderTarget[] = [];
    for (const target of localMatches) {
      const key =
        target.item.kind === "card"
          ? `${target.item.name.toLowerCase()}::${(target.item.flavorName ?? "").toLowerCase()}::${(target.item.setCode ?? target.item.setName).toLowerCase()}::${(target.item.number ?? "").toLowerCase()}::${target.item.finish.toLowerCase()}`
          : target.assetId;
      seenKeys.add(key);
      combined.push(target);
    }
    for (const target of catalogSearch.results) {
      const key =
        target.item.kind === "card"
          ? `${target.item.name.toLowerCase()}::${(target.item.flavorName ?? "").toLowerCase()}::${(target.item.setCode ?? target.item.setName).toLowerCase()}::${(target.item.number ?? "").toLowerCase()}::${target.item.finish.toLowerCase()}`
          : target.assetId;
      if (seenKeys.has(key)) continue;
      seenKeys.add(key);
      combined.push(target);
    }
    return combined;
  }, [buyTargets, catalogSearch.results, needle]);

  const visibleSell = useMemo(
    () => shownSell.slice(0, visibleSellCount),
    [shownSell, visibleSellCount],
  );
  const visibleBuy = useMemo(
    () => shownBuy.slice(0, visibleBuyCount),
    [shownBuy, visibleBuyCount],
  );

  const chosenSell =
    (isHolding ? held?.asset : null) ??
    listable.find((asset) => asset.id === chosenId) ??
    held?.asset ??
    shownSell[0] ??
    null;
  const chosenBuy =
    shownBuy.find((target) => target.assetId === chosenId) ??
    shownBuy[0] ??
    null;

  const shownStage = isHolding ? "terms" : stage;
  const effectiveMode = isHolding ? "sell" : mode;
  const activeItem =
    effectiveMode === "sell"
      ? (chosenSell?.item ?? null)
      : (chosenBuy?.item ?? null);
  const activeAssetId =
    effectiveMode === "sell"
      ? (chosenSell?.id ?? null)
      : (chosenBuy?.assetId ?? null);

  const available = chosenSell?.available ?? 0;
  const activeQty = isHolding
    ? held.quantity
    : effectiveMode === "sell"
      ? Math.max(1, Math.min(Math.max(1, available), quantity))
      : Math.max(1, quantity);

  const parsedUnit = readWhole(unitPrice);
  const unitInvalid =
    parsedUnit === "invalid" || parsedUnit === null || parsedUnit < 1;
  const grossTotal = isHolding
    ? held.total
    : !unitInvalid
      ? activeQty * parsedUnit
      : null;

  const fee =
    effectiveMode === "sell" && grossTotal !== null
      ? marketplaceFeeCoins(activeQty, grossTotal)
      : null;
  const netProceeds =
    grossTotal !== null && fee !== null ? grossTotal - fee : null;
  const shortOfCoins =
    effectiveMode === "buy" &&
    grossTotal !== null &&
    balance !== null &&
    grossTotal > balance;

  const topBid = activeAssetId ? (topBidByAsset?.get(activeAssetId) ?? null) : null;
  const lowestAsk = activeAssetId
    ? (lowestAskByAsset?.get(activeAssetId) ??
      (effectiveMode === "buy" ? (chosenBuy?.referenceUnitPrice ?? null) : null))
    : null;
  const refPrice =
    effectiveMode === "sell"
      ? (topBid ?? lowestAsk)
      : (lowestAsk ?? topBid);
  const restrictedBand =
    tradeRestricted && refPrice !== null && refPrice > 0
      ? {
          min: Math.max(1, Math.floor(refPrice * 0.6)),
          max: Math.max(1, Math.ceil(refPrice * 1.4)),
        }
      : null;
  const outOfBand =
    !unitInvalid &&
    restrictedBand !== null &&
    (parsedUnit < restrictedBand.min || parsedUnit > restrictedBand.max);
  const atListingCap = Boolean(
    tradeRestricted && effectiveMode === "sell" && activeListingCount >= 5,
  );

  const sellCrossesBid =
    effectiveMode === "sell" &&
    !unitInvalid &&
    topBid !== null &&
    parsedUnit <= topBid;
  const buyCrossesAsk =
    effectiveMode === "buy" &&
    !unitInvalid &&
    lowestAsk !== null &&
    parsedUnit >= lowestAsk;

  const enterPick = (nextMode: "sell" | "buy") => {
    setMode(nextMode);
    setQuery("");
    setChosenId(
      nextMode === "sell"
        ? (listable[0]?.id ?? null)
        : (buyTargets[0]?.assetId ?? null),
    );
    setQuantity(1);
    setUnitPrice("");
    setTouched(false);
    setStage("pick");
  };

  const enterTerms = (id: string) => {
    setChosenId(id);
    setQuantity(1);
    setTouched(false);
    if (mode === "buy") {
      const target = shownBuy.find((t) => t.assetId === id);
      const hint =
        target?.highestBidPrice != null
          ? target.highestBidPrice + 1
          : target?.referenceUnitPrice;
      setUnitPrice(hint ? String(hint) : "");
    } else {
      const bid = topBidByAsset?.get(id) ?? null;
      setUnitPrice(bid ? String(bid) : "");
    }
    setStage("terms");
  };

  const submitSell = () => {
    if (!chosenSell || unitInvalid || grossTotal === null || !canTrade) {
      setTouched(true);
      return;
    }
    onCreate(chosenSell.id, activeQty, grossTotal);
  };

  const submitBuy = async () => {
    if (
      !chosenBuy ||
      !onPlaceBuyOrder ||
      unitInvalid ||
      shortOfCoins ||
      grossTotal === null
    ) {
      setTouched(true);
      return;
    }
    setBuyPending(true);
    try {
      const res = await onPlaceBuyOrder({
        assetId: chosenBuy.assetId,
        quantity: activeQty,
        unitPriceCoins: parsedUnit,
      });
      if (res.ok) {
        onClose();
      } else {
        toast.error(
          formatCoinText(
            friendlyErrorMessage(res.message, "Couldn’t place buy order."),
          ),
        );
      }
    } finally {
      setBuyPending(false);
    }
  };

  const dialogClass =
    shownStage === "intent"
      ? s.intentDialog
      : shownStage === "pick"
        ? s.splitDialogWide
        : `${s.splitDialog} ${s.splitDialogNoClose}`;

  return (
    <Dialog
      open={open}
      title="Create listing"
      chrome="bare"
      className={dialogClass}
      busy={isBusyClosing}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (isBusyClosing) return;
        if (stageKind === "rejected" || isUnconfirmed) onDismissRejection();
        onClose();
      }}
    >
      {shownStage === "intent" ? (
        <div className={s.intentBody}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>Create listing</h3>
            <p className={s.splitSubtitle}>What would you like to do?</p>
          </div>
          <div className={s.intentGrid}>
            <button
              type="button"
              className={s.intentCard}
              disabled={!canBuyOrder}
              onClick={() => enterPick("buy")}
            >
              <span className={s.intentStage} aria-hidden="true">
                <span className={s.intentGlow} />
                <img className={s.intentBuyCoinEcho} src={COIN} alt="" />
                <span className={s.intentBuyCardSilhouette}>
                  <span className={s.intentSilhouetteArt} />
                  <span className={s.intentSilhouetteLines} />
                </span>
                <img className={s.intentBuyCoinPrimary} src={COIN} alt="" />
              </span>
              <span className={s.intentCardCopy}>
                <span className={s.intentCardTitle}>Buy</span>
                <span className={s.intentCardSub}>Bid on any product</span>
              </span>
            </button>
            <button
              type="button"
              className={s.intentCard}
              disabled={!canTrade}
              onClick={() => enterPick("sell")}
            >
              <span className={s.intentStage} aria-hidden="true">
                <span className={s.intentGlow} />
                {sampleCard && sampleCard.kind === "card" && sampleCard.faceUrl ? (
                  <span className={s.intentSellBackCard}>
                    <img
                      className={s.pickerThumbImg}
                      src={sampleCard.faceUrl}
                      alt=""
                      loading="eager"
                    />
                  </span>
                ) : (
                  <span className={s.intentBuyCardSilhouette}>
                    <span className={s.intentSilhouetteArt} />
                    <span className={s.intentSilhouetteLines} />
                  </span>
                )}
                {samplePack && (
                  <span className={s.intentSellFrontPack}>
                    <ListingArt item={samplePack} hideFinishTag />
                  </span>
                )}
              </span>
              <span className={s.intentCardCopy}>
                <span className={s.intentCardTitle}>Sell</span>
                <span className={s.intentCardSub}>List items you own</span>
              </span>
            </button>
          </div>
        </div>
      ) : shownStage === "pick" ? (
        <div className={s.splitStageGrid}>
          <SplitShowcase item={activeItem} />
          <div className={s.splitControls}>
            {canBuyOrder && (
              <div className={s.splitTopNav}>
                <button
                  type="button"
                  className={s.splitBackBtn}
                  onClick={() => setStage("intent")}
                >
                  <ChevronLeft aria-hidden="true" />
                  Back
                </button>
              </div>
            )}

            <div className={s.splitHeader}>
              <h3 className={s.splitTitle}>Select product</h3>
            </div>

            <div className={s.modalPickerSearch}>
              <TextField
                type="search"
                label="Search products"
                placeholder="Search cards, foils, sealed…"
                hideLabel
                treatment="compact-form"
                value={query}
                onValueChange={setQuery}
                data-autofocus=""
              />
            </div>

            <div
              ref={pickerListRef}
              className={s.splitPickerList}
              role="listbox"
              aria-label={
                effectiveMode === "sell"
                  ? "Listable items in your collection"
                  : "Products available for buy orders"
              }
              onScroll={(event) => {
                const el = event.currentTarget;
                if (el.scrollHeight - el.scrollTop - el.clientHeight < 180) {
                  if (effectiveMode === "sell") {
                    if (visibleSellCount < shownSell.length) {
                      setPageState((cur) => {
                        const base = cur.key === listKey ? cur.sell : 32;
                        return {
                          key: listKey,
                          sell: Math.min(shownSell.length, base + 32),
                          buy: cur.key === listKey ? cur.buy : 32,
                        };
                      });
                    }
                  } else if (visibleBuyCount < shownBuy.length) {
                    setPageState((cur) => {
                      const base = cur.key === listKey ? cur.buy : 32;
                      return {
                        key: listKey,
                        sell: cur.key === listKey ? cur.sell : 32,
                        buy: Math.min(shownBuy.length, base + 32),
                      };
                    });
                  } else if (catalogSearch.loadMore) {
                    catalogSearch.loadMore();
                  }
                }
              }}
            >
              {effectiveMode === "sell" ? (
                assets === null ? (
                  <p className={s.pickerQuiet} role="status">
                    <span className={s.spinner} aria-hidden="true" />
                    Loading your collection…
                  </p>
                ) : visibleSell.length > 0 ? (
                  visibleSell.map((asset) => {
                    const selected = chosenSell?.id === asset.id;
                    const treatment =
                      asset.item.kind === "card"
                        ? formatDisplayTreatment(asset.item.finish)
                        : null;
                    return (
                      <button
                        key={asset.id}
                        type="button"
                        role="option"
                        aria-selected={selected}
                        className={s.modalPickerRow}
                        onClick={() => setChosenId(asset.id)}
                        onDoubleClick={() => enterTerms(asset.id)}
                      >
                        <span className={s.modalPickerThumb} aria-hidden="true">
                          <ListingArt item={asset.item} hideFinishTag />
                        </span>
                        <span className={s.myMarketRowBody}>
                          <span className={s.myMarketRowTitleLine}>
                            <span className={s.myMarketRowName}>
                              {displayListingName(asset.item)}
                            </span>
                          </span>
                          <span className={s.myMarketRowMeta}>
                            <SetBadge
                              setCode={asset.item.setCode}
                              setName={asset.item.setName}
                              variant="full"
                              size="sm"
                            />
                            {treatment && <span>{` · ${treatment}`}</span>}
                          </span>
                        </span>
                        <span
                          className={s.pickerQtyBadge}
                          aria-label={formatQuantity(
                            asset.item.kind,
                            asset.available,
                          )}
                        >
                          ×{asset.available}
                        </span>
                      </button>
                    );
                  })
                ) : (
                  <div className={s.myMarketEmpty}>
                    <EmptyState
                      title={
                        needle && listable.length > 0
                          ? "No matching items."
                          : "No listable items in your collection."
                      }
                    />
                  </div>
                )
              ) : visibleBuy.length > 0 ? (
                visibleBuy.map((target) => {
                  const selected = chosenBuy?.assetId === target.assetId;
                  const treatment =
                    target.item.kind === "card"
                      ? formatDisplayTreatment(target.item.finish)
                      : null;
                  const thumbSrc =
                    target.thumbUrl ??
                    (target.item.kind === "card" ? target.item.faceUrl : null);
                  return (
                    <button
                      key={target.assetId}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      className={s.modalPickerRow}
                      onClick={() => setChosenId(target.assetId)}
                      onDoubleClick={() => enterTerms(target.assetId)}
                    >
                      <span className={s.modalPickerThumb} aria-hidden="true">
                        {target.item.kind === "card" && thumbSrc ? (
                          <img
                            className={s.pickerThumbImg}
                            src={thumbSrc}
                            alt=""
                            loading="lazy"
                            decoding="async"
                          />
                        ) : (
                          <ListingArt item={target.item} hideFinishTag />
                        )}
                      </span>
                      <span className={s.myMarketRowBody}>
                        <span className={s.myMarketRowTitleLine}>
                          <span className={s.myMarketRowName}>
                            {displayListingName(target.item)}
                          </span>
                        </span>
                        <span className={s.myMarketRowMeta}>
                          <SetBadge
                            setCode={target.item.setCode}
                            setName={target.item.setName}
                            variant="full"
                            size="sm"
                          />
                          {treatment && <span>{` · ${treatment}`}</span>}
                        </span>
                      </span>
                      <span className={s.modalPickerEnd}>
                        {target.referenceUnitPrice !== null ? (
                          <>
                            <img className={s.inlineCoin} src={COIN} alt="" />
                            {target.referenceUnitPrice.toLocaleString("en-US")}
                          </>
                        ) : (
                          "—"
                        )}
                      </span>
                    </button>
                  );
                })
              ) : (
                <div className={s.myMarketEmpty}>
                  <EmptyState title="No matching products." />
                </div>
              )}
            </div>

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={
                  effectiveMode === "sell" ? !chosenSell : !chosenBuy
                }
                onClick={() => {
                  const nextId =
                    effectiveMode === "sell"
                      ? chosenSell?.id
                      : chosenBuy?.assetId;
                  if (nextId) enterTerms(nextId);
                }}
              >
                Continue
              </button>
            </div>
          </div>
        </div>
      ) : activeItem ? (
        <div className={s.splitStageGrid}>
          <SplitShowcase item={activeItem} />

          <div className={s.splitControls}>
            {!isHolding && (
              <div className={s.splitTopNav}>
                <button
                  type="button"
                  className={s.splitBackBtn}
                  disabled={isFrozen}
                  onClick={() => {
                    if (stageKind === "rejected") onDismissRejection();
                    setStage("pick");
                  }}
                >
                  <ChevronLeft aria-hidden="true" />
                  Back
                </button>
              </div>
            )}

            <div className={s.splitHeader}>
              <h3 className={s.splitTitle}>{displayListingName(activeItem)}</h3>
              <p className={s.splitSubtitle}>
                <SetBadge
                  setCode={activeItem.setCode}
                  setName={activeItem.setName}
                  variant="full"
                  size="sm"
                />
                {effectiveMode === "sell" ? (
                  <span>
                    {`· ${formatQuantity(activeItem.kind, available)} owned`}
                  </span>
                ) : (
                  balance !== null && (
                    <>
                      <span>· Balance</span>
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      <span>{balance.toLocaleString("en-US")}</span>
                    </>
                  )
                )}
              </p>
            </div>

            {(effectiveMode === "buy" || available > 1) && (
              <QuantityStepper
                label="Quantity"
                ariaLabel="Quantity"
                treatment="pill"
                value={activeQty}
                min={1}
                max={effectiveMode === "sell" ? available : undefined}
                disabled={isFrozen}
                onChange={(next) => {
                  if (stageKind === "rejected") onDismissRejection();
                  setQuantity(next);
                }}
              />
            )}

            <div className={s.splitPriceField}>
              <div className={s.splitFieldLabelRow}>
                <label
                  className={s.splitFieldLabel}
                  htmlFor="new-order-unit-price"
                >
                  {effectiveMode === "sell" ? "Price each" : "Offer each"}
                </label>
                {outOfBand && restrictedBand && held?.stage.kind !== "rejected" && (
                  <span className={s.splitFieldRangeHint}>
                    {`Allowed: ${restrictedBand.min.toLocaleString("en-US")}–${restrictedBand.max.toLocaleString("en-US")}`}
                  </span>
                )}
              </div>
              <div
                className={s.splitPriceInputWrap}
                data-invalid={
                  outOfBand || (touched && (unitInvalid || shortOfCoins))
                    ? "true"
                    : undefined
                }
              >
                <input
                  id="new-order-unit-price"
                  className={s.modalPriceInput}
                  inputMode="numeric"
                  placeholder="0"
                  value={
                    isHolding
                      ? String(
                          Math.round(held.total / Math.max(1, held.quantity)),
                        )
                      : unitPrice
                  }
                  disabled={isFrozen}
                  aria-invalid={
                    outOfBand || (touched && (unitInvalid || shortOfCoins))
                      ? true
                      : undefined
                  }
                  onChange={(event) => {
                    if (stageKind === "rejected") onDismissRejection();
                    setUnitPrice(event.currentTarget.value);
                  }}
                  onBlur={() => setTouched(true)}
                />
                <img className={s.inlineCoin} src={COIN} alt="" />
              </div>

              {!outOfBand && sellCrossesBid && topBid !== null && (
                <div className={s.splitAutoCrossPill}>
                  <span>Top bid</span>
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>{topBid.toLocaleString("en-US")}</span>
                  <span>· fills immediately</span>
                </div>
              )}

              {!outOfBand && buyCrossesAsk && lowestAsk !== null && (
                <div className={s.splitAutoCrossPill}>
                  <span>Matches ask</span>
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>{lowestAsk.toLocaleString("en-US")}</span>
                  <span>· fills immediately</span>
                </div>
              )}
            </div>

            <div className={s.splitLedger}>
              {effectiveMode === "sell" && fee !== null && fee > 0 && (
                <div className={s.splitLedgerRow}>
                  <span>3% fee</span>
                  <span>{`-${fee.toLocaleString("en-US")}`}</span>
                </div>
              )}
              <div className={s.splitLedgerDivider} aria-hidden="true" />
              <div className={s.splitTotalRow}>
                <span>
                  {effectiveMode === "sell" ? "You receive" : "Total"}
                </span>
                <span className={s.splitTotalVal}>
                  {effectiveMode === "sell" ? (
                    netProceeds !== null ? (
                      <>
                        <img className={s.inlineCoin} src={COIN} alt="" />
                        {netProceeds.toLocaleString("en-US")}
                      </>
                    ) : (
                      "—"
                    )
                  ) : grossTotal !== null ? (
                    <>
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      {grossTotal.toLocaleString("en-US")}
                    </>
                  ) : (
                    "—"
                  )}
                </span>
              </div>
            </div>

            {held?.stage.kind === "rejected" && (
              <p
                role="alert"
                className={s.splitFieldRangeHint}
                style={{ margin: 0, textAlign: "left" }}
              >
                {formatCoinText(held.stage.message)}
              </p>
            )}

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={
                  isUnconfirmed
                    ? isCheckingUnconfirmed
                    : isFrozen ||
                      atListingCap ||
                      outOfBand ||
                      (effectiveMode === "sell" && !canTrade) ||
                      (touched && (unitInvalid || shortOfCoins))
                }
                onClick={() => {
                  if (isUnconfirmed) {
                    onCheck();
                  } else if (effectiveMode === "sell") {
                    if (stageKind === "rejected") onDismissRejection();
                    submitSell();
                  } else {
                    void submitBuy();
                  }
                }}
              >
                {isUnconfirmed ? (
                  isCheckingUnconfirmed ? (
                    "Checking…"
                  ) : (
                    "Check status"
                  )
                ) : atListingCap ? (
                  "5 / 5 active listings"
                ) : effectiveMode === "sell" ? (
                  grossTotal !== null ? (
                    <>
                      {`List ${activeQty} for ${grossTotal.toLocaleString("en-US")}`}
                      <img className={s.inlineCoinBtn} src={COIN} alt="" />
                    </>
                  ) : (
                    "List item"
                  )
                ) : grossTotal !== null ? (
                  <>
                    {`Place bid · ${grossTotal.toLocaleString("en-US")}`}
                    <img className={s.inlineCoinBtn} src={COIN} alt="" />
                  </>
                ) : (
                  "Place bid"
                )}
              </button>
              {isUnconfirmed ? (
                <button
                  type="button"
                  className={s.splitCancelLink}
                  disabled={isCheckingUnconfirmed}
                  onClick={() => {
                    onDismissRejection();
                    onClose();
                  }}
                >
                  Dismiss
                </button>
              ) : (
                <button
                  type="button"
                  className={s.splitCancelLink}
                  disabled={isFrozen}
                  onClick={() => {
                    if (stageKind === "rejected") onDismissRejection();
                    onClose();
                  }}
                >
                  Cancel
                </button>
              )}
            </div>
          </div>
        </div>
      ) : null}
    </Dialog>
  );
}
