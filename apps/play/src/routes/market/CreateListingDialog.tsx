import {
  useDeferredValue,
  useEffect,
  useMemo,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { formatCoinText } from "../../lib/coin-text";
import { friendlyErrorMessage } from "../../lib/friendly-errors";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  QuantityStepper,
  SplitStageBackdrop,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  displayListingName,
  marketplaceFeeCoins,
  readWhole,
  type ListableAsset,
  type Operation,
} from "../../market/listing-sources";
import { useScryfallCatalogSearch } from "../../market/scryfall-catalog-search";
import { BidProductRow } from "./BidProductRow";
import {
  VirtualPickerList,
  type VirtualPickerEntry,
} from "./VirtualPickerList";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { SetBadge } from "../../components/SetBadge";
import {
  ItemShowcase,
  StepHeader,
  type BuyOrderTarget,
} from "./BuyOrderDialog";
import {
  COIN,
  formatDisplayTreatment,
  formatQuantity,
  ListingArt,
} from "./ListingDialogs";
import {
  compareListingItems,
  priceBand,
  productGroupLabel,
  productKey,
  productMatcher,
  suggestedOffer,
} from "./order-draft";
import * as s from "./market.css";

/**
 * Create a listing in three steps:
 * 1. Buy or Sell, as two full-height chambers.
 * 2. Select the item, previewed live and named in the split stage's chamber.
 * 3. Set the price and confirm, with what it comes to in a recessed ledger.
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
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [unitPrice, setUnitPrice] = useState("");
  const [touched, setTouched] = useState(false);
  const [pendingTarget, setPendingTarget] = useState<BuyOrderTarget | null>(null);
  const buyPending = pendingTarget !== null;

  useEffect(() => {
    if (!open) return;
    setMode("sell");
    setStage(canBuyOrder ? "intent" : "pick");
    setQuery("");
    setChosenId(null);
    setQuantity(1);
    setUnitPrice("");
    setTouched(false);
    setPendingTarget(null);
  }, [open, canBuyOrder]);

  const held = operation?.kind === "create" ? operation : null;
  const stageKind = held?.stage.kind ?? null;
  const isHolding =
    held !== null && (stageKind === "pending" || stageKind === "unconfirmed");
  useToastFeedback(
    open && stageKind === "unconfirmed"
      ? [
          {
            id: "create-listing-stage",
            tone: "error",
            text: "Listing not confirmed.",
          },
        ]
      : open && held?.stage.kind === "rejected"
        ? [
            {
              id: `create-listing-rejected-${held.asset.id}-${held.total}`,
              tone: "error",
              text: held.stage.message,
              onDismiss: onDismissRejection,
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
        .sort((a, b) => compareListingItems(a.item, b.item)),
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
  const sampleCardBlurred = useContentWarningBlurred(
    sampleCard?.kind === "card" ? sampleCard.name : "",
  );
  const buySampleCard = useMemo(() => {
    const sampleName = sampleCard?.kind === "card" ? sampleCard.name : null;
    return (
      buyTargets.find(
        ({ item }) =>
          item.kind === "card" && item.faceUrl && item.name !== sampleName,
      )?.item ?? null
    );
  }, [buyTargets, sampleCard]);
  const buySampleBlurred = useContentWarningBlurred(
    buySampleCard?.kind === "card" ? buySampleCard.name : "",
  );
  const samplePack = useMemo(
    () =>
      listable.find((a) => a.item.kind === "pack")?.item ??
      buyTargets.find((t) => t.item.kind === "pack")?.item ??
      null,
    [listable, buyTargets],
  );

  const matchesItem = useMemo(() => productMatcher(needle), [needle]);
  const shownSell = useMemo(
    () => listable.filter((asset) => matchesItem(asset.item)),
    [listable, matchesItem],
  );

  const catalogSearch = useScryfallCatalogSearch(
    query,
    open && !isHolding && (mode === "buy" || canBuyOrder),
  );

  const shownBuy = useMemo(() => {
    const localMatches = buyTargets.filter((target) =>
      matchesItem(target.item),
    );
    const seenKeys = new Set<string>();
    const cards: BuyOrderTarget[] = [];
    const packs: BuyOrderTarget[] = [];
    for (const target of localMatches) {
      const key = productKey(target);
      seenKeys.add(key);
      if (target.item.kind === "card") cards.push(target);
      else packs.push(target);
    }
    for (const target of catalogSearch.results) {
      const key = productKey(target);
      if (seenKeys.has(key)) continue;
      seenKeys.add(key);
      if (target.item.kind === "card") cards.push(target);
      else packs.push(target);
    }
    cards.sort((a, b) => compareListingItems(a.item, b.item));
    packs.sort((a, b) => compareListingItems(a.item, b.item));
    // While more pages of catalog cards are still available to stream, keep
    // sealed packs out of the end of the infinite card stream so scrolling
    // triggers catalog pagination seamlessly instead of jumping.
    const includePacks = !catalogSearch.loadMore || cards.length === 0;
    return includePacks ? [...cards, ...packs] : cards;
  }, [buyTargets, catalogSearch.results, catalogSearch.loadMore, matchesItem]);

  // Only the picker may fall back to another result. Never transfer entered
  // terms to a different asset when inventory or catalogue results refresh.
  const selectedSell = listable.find((asset) => asset.id === chosenId);
  const selectedBuy = pendingTarget ?? shownBuy.find((target) => target.assetId === chosenId);
  const missingItem = mode === "sell" ? !selectedSell : !selectedBuy;
  const shownStage = isHolding ? "terms" : stage === "terms" && missingItem ? "pick" : stage;
  const chosenSell = isHolding
    ? held.asset
    : shownStage === "pick"
      ? shownSell.find((asset) => asset.id === chosenId) ?? shownSell[0]
      : selectedSell;
  const chosenBuy = shownStage === "pick"
    ? shownBuy.find((target) => target.assetId === chosenId) ?? shownBuy[0]
    : selectedBuy;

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
  const restrictedBand = priceBand(tradeRestricted, refPrice);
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
    setChosenId(null);
    setQuantity(1);
    setUnitPrice("");
    setTouched(false);
    setStage("pick");
  };

  const enterTerms = (id: string) => {
    if (query !== deferredQuery || isFrozen) return;
    setChosenId(id);
    setQuantity(1);
    setTouched(false);
    if (mode === "buy") {
      const target = shownBuy.find((t) => t.assetId === id);
      setUnitPrice(target ? suggestedOffer(target) : "");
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
      buyPending ||
      !chosenBuy ||
      !onPlaceBuyOrder ||
      unitInvalid ||
      shortOfCoins ||
      grossTotal === null
    ) {
      setTouched(true);
      return;
    }
    setPendingTarget(chosenBuy);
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
      setPendingTarget(null);
    }
  };

  return (
    <Dialog
      open={open}
      title="Create listing"
      chrome="bare"
      showCloseButton={shownStage !== "terms"}
      className={shownStage === "intent" ? s.intentDialog : s.splitDialog}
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
          <div className={s.intentHeader}>
            <h3 className={s.splitTitle}>Create listing</h3>
          </div>
          <div className={s.intentGrid}>
            <button
              type="button"
              className={s.intentCard}
              disabled={!canBuyOrder}
              onClick={() => enterPick("buy")}
            >
              <SplitStageBackdrop
                artUrl={
                  buySampleCard?.kind === "card" && !buySampleBlurred
                    ? buySampleCard.faceUrl
                    : null
                }
              />
              <span className={s.intentGlow} aria-hidden="true" />
              <span className={s.intentStage} aria-hidden="true">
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
              <SplitStageBackdrop
                artUrl={
                  sampleCard?.kind === "card" && !sampleCardBlurred
                    ? sampleCard.faceUrl
                    : null
                }
              />
              <span className={s.intentGlow} aria-hidden="true" />
              <span className={s.intentStage} aria-hidden="true">
                {sampleCard && sampleCard.kind === "card" && sampleCard.faceUrl ? (
                  <span className={s.intentSellBackCard}>
                    <img
                      className={s.pickerThumbImg}
                      style={
                        sampleCardBlurred
                          ? { filter: "blur(10px)", transform: "scale(1.08)" }
                          : undefined
                      }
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
          <ItemShowcase item={activeItem} />
          <div className={s.splitControls}>
            <StepHeader
              title="Select item"
              onBack={canBuyOrder ? () => setStage("intent") : undefined}
            />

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

            {effectiveMode === "sell" ? (
              assets === null ? (
                <div
                  className={s.splitPickerList}
                  role="listbox"
                  aria-label="Listable items in your collection"
                >
                  <p className={s.pickerQuiet} role="status">
                    <span className={s.spinner} aria-hidden="true" />
                    Loading your collection…
                  </p>
                </div>
              ) : (
                <VirtualPickerList
                  resetKey={listKey}
                  ariaLabel="Listable items in your collection"
                  entries={shownSell.flatMap<VirtualPickerEntry>((asset, index) => {
                    const prevKind = index > 0 ? shownSell[index - 1]!.item.kind : null;
                    const selected = chosenSell?.id === asset.id;
                    const treatment =
                      asset.item.kind === "card"
                        ? formatDisplayTreatment(asset.item.finish)
                        : null;
                    const itemEntry: VirtualPickerEntry = {
                      kind: "item",
                      key: asset.id,
                      render: () => (
                        <button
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
                      ),
                    };
                    return asset.item.kind !== prevKind
                      ? [
                          {
                            kind: "group",
                            key: `sell-group-${asset.item.kind}`,
                            label: productGroupLabel(asset.item.kind),
                          },
                          itemEntry,
                        ]
                      : [itemEntry];
                  })}
                  empty={
                    <div className={s.myMarketEmpty}>
                      <EmptyState
                        title={
                          needle && listable.length > 0
                            ? "No matching items."
                            : "No listable items in your collection."
                        }
                      />
                    </div>
                  }
                />
              )
            ) : catalogSearch.state === "loading" &&
              !shownBuy.some((target) => target.item.kind === "card") ? (
              <div
                className={s.splitPickerList}
                role="listbox"
                aria-label="Products available for buy orders"
              >
                <p className={s.pickerQuiet} role="status">
                  <span className={s.spinner} aria-hidden="true" />
                  Loading catalogue…
                </p>
              </div>
            ) : (
              <VirtualPickerList
                resetKey={listKey}
                ariaLabel="Products available for buy orders"
                loadMore={catalogSearch.loadMore}
                isLoadingMore={catalogSearch.isLoadingMore}
                entries={shownBuy.flatMap<VirtualPickerEntry>((target, index) => {
                  const prevKind = index > 0 ? shownBuy[index - 1]!.item.kind : null;
                  const itemEntry: VirtualPickerEntry = {
                    kind: "item",
                    key: target.assetId,
                    render: () => (
                      <BidProductRow
                        target={target}
                        selected={chosenBuy?.assetId === target.assetId}
                        compactArt
                        onSelect={() => setChosenId(target.assetId)}
                        onConfirm={() => enterTerms(target.assetId)}
                      />
                    ),
                  };
                  return target.item.kind !== prevKind
                    ? [
                        {
                          kind: "group",
                          key: `buy-group-${target.item.kind}`,
                          label: productGroupLabel(target.item.kind),
                        },
                        itemEntry,
                      ]
                    : [itemEntry];
                })}
                empty={
                  <div className={s.myMarketEmpty}>
                    <EmptyState title="No matching products." />
                  </div>
                }
              />
            )}

            <div className={s.splitFooter}>
              <ActionButton
                emphasis="primary"
                treatment="form"
                className={s.splitAction}
                disabled={
                  query !== deferredQuery || (effectiveMode === "sell" ? !chosenSell : !chosenBuy)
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
              </ActionButton>
            </div>
          </div>
        </div>
      ) : activeItem ? (
        <div className={s.splitStageGrid}>
          <ItemShowcase item={activeItem} />

          <div className={s.splitControls}>
            <StepHeader
              title={effectiveMode === "sell" ? "Set price" : "Place bid"}
              backDisabled={isFrozen}
              onBack={
                isHolding
                  ? undefined
                  : () => {
                      if (stageKind === "rejected") onDismissRejection();
                      setStage("pick");
                    }
              }
            >
              {effectiveMode === "sell" && (
                <p className={s.splitSubtitle}>
                  {`${formatQuantity(activeItem.kind, available)} owned`}
                </p>
              )}
            </StepHeader>

            <div className={s.splitFields}>
              {(effectiveMode === "buy" || available > 1) && (
                <QuantityStepper
                  label="Quantity"
                  ariaLabel="Quantity"
                  size="lg"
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

              <div className={s.splitPriceGroup}>
                <TextField
                  id="new-order-unit-price"
                  label={effectiveMode === "sell" ? "Price each" : "Offer each"}
                  className={s.splitPriceField}
                  leading={<img className={s.inlineCoin} src={COIN} alt="" />}
                  format="integer"
                  min={1}
                  maxDigits={9}
                  autoComplete="off"
                  placeholder="0"
                  value={
                    isHolding
                      ? String(
                          Math.round(held.total / Math.max(1, held.quantity)),
                        )
                      : unitPrice
                  }
                  disabled={isFrozen}
                  {...(outOfBand &&
                  restrictedBand &&
                  held?.stage.kind !== "rejected"
                    ? {
                        error: `Allowed: ${restrictedBand.min.toLocaleString("en-US")}–${restrictedBand.max.toLocaleString("en-US")}`,
                      }
                    : {})}
                  aria-invalid={
                    outOfBand || (touched && (unitInvalid || shortOfCoins))
                      ? true
                      : undefined
                  }
                  onValueChange={(next) => {
                    if (stageKind === "rejected") onDismissRejection();
                    setUnitPrice(next);
                  }}
                  onBlur={() => setTouched(true)}
                />

                <div className={s.splitPriceAside}>
                  {!outOfBand && sellCrossesBid && topBid !== null && (
                    <div className={s.splitAutoCross}>
                      <span>Top bid</span>
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      <span>{topBid.toLocaleString("en-US")}</span>
                      <span>· fills immediately</span>
                    </div>
                  )}
                  {!outOfBand && buyCrossesAsk && lowestAsk !== null && (
                    <div className={s.splitAutoCross}>
                      <span>Matches ask</span>
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      <span>{lowestAsk.toLocaleString("en-US")}</span>
                      <span>· fills immediately</span>
                    </div>
                  )}
                </div>
              </div>

              <div className={s.splitLedger}>
                {effectiveMode === "sell" && fee !== null && fee > 0 && (
                  <>
                    <div className={s.splitLedgerRow}>
                      <span>3% fee</span>
                      <span className={s.splitLedgerVal}>
                        {`-${fee.toLocaleString("en-US")}`}
                      </span>
                    </div>
                    <div className={s.splitLedgerDivider} aria-hidden="true" />
                  </>
                )}
                {effectiveMode === "buy" && balance !== null && (
                  <>
                    <div className={s.splitLedgerRow}>
                      <span>Balance</span>
                      <span className={s.splitLedgerVal}>
                        <img className={s.inlineCoin} src={COIN} alt="" />
                        {balance.toLocaleString("en-US")}
                      </span>
                    </div>
                    <div className={s.splitLedgerDivider} aria-hidden="true" />
                  </>
                )}
                <div className={s.splitTotalRow}>
                  <span>
                    {effectiveMode === "sell" ? "You receive" : "Total"}
                  </span>
                  <CoinAmount
                    amount={effectiveMode === "sell" ? netProceeds : grossTotal}
                    iconSrc={COIN}
                    className={s.splitTotalCoins}
                  />
                </div>
              </div>
            </div>

            <div className={s.splitFooter}>
              <ActionButton
                emphasis="primary"
                treatment="form"
                className={s.splitAction}
                pending={isBusyClosing}
                pendingPlacement="start"
                disabled={
                  isUnconfirmed
                    ? isCheckingUnconfirmed
                    : isFrozen ||
                      atListingCap ||
                      outOfBand ||
                      (effectiveMode === "sell" && !canTrade) ||
                      unitInvalid ||
                      shortOfCoins ||
                      grossTotal === null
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
              </ActionButton>
              <button
                type="button"
                className={s.splitCancelLink}
                disabled={isUnconfirmed ? isCheckingUnconfirmed : isFrozen}
                onClick={() => {
                  if (isUnconfirmed || stageKind === "rejected")
                    onDismissRejection();
                  onClose();
                }}
              >
                {isUnconfirmed ? "Dismiss" : "Cancel"}
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </Dialog>
  );
}
