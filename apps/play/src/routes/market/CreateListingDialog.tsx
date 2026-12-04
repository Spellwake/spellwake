import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { ChevronLeft } from "@spellwake/ui/icons";
import { Dialog, EmptyState, TextField } from "@spellwake/ui";
import {
  listingName,
  marketplaceFeeCoins,
  readWhole,
  type ListableAsset,
  type Operation,
} from "../../market/listing-sources";
import { useScryfallCatalogSearch } from "../../market/scryfall-catalog-search";
import type { BuyOrderTarget } from "./BuyOrderDialog";
import {
  COIN,
  formatQuantity,
  isSpecialFinish,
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
  const [stage, setStage] = useState<"intent" | "pick" | "terms">("intent");
  const [query, setQuery] = useState("");
  const pickerListRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(pickerListRef, `${mode}|${query}`);
  const [visibleBuyCount, setVisibleBuyCount] = useState(32);
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [unitPrice, setUnitPrice] = useState("");
  const [touched, setTouched] = useState(false);
  const [buyPending, setBuyPending] = useState(false);
  const [buyError, setBuyError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setMode("sell");
    setStage(canBuyOrder ? "intent" : "pick");
    setQuery("");
    setVisibleBuyCount(32);
    setChosenId(null);
    setQuantity(1);
    setUnitPrice("");
    setTouched(false);
    setBuyPending(false);
    setBuyError(null);
  }, [open, canBuyOrder]);

  const held = operation?.kind === "create" ? operation : null;
  const stageKind = held?.stage.kind ?? null;
  const isFrozen =
    stageKind === "pending" || stageKind === "unconfirmed" || buyPending;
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

  const needle = query.trim().toLowerCase();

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

  const shownSell = useMemo(
    () =>
      listable.filter((asset) =>
        [
          listingName(asset.item),
          asset.item.setName,
          asset.item.setCode ?? "",
          asset.item.kind === "card" ? asset.item.finish : "sealed pack",
        ]
          .join(" ")
          .toLowerCase()
          .includes(needle),
      ),
    [listable, needle],
  );

  const catalogSearch = useScryfallCatalogSearch(
    query,
    open && !held && mode === "buy",
  );

  const shownBuy = useMemo(() => {
    const localMatches = buyTargets.filter((target) =>
      [
        listingName(target.item),
        target.item.setName,
        target.item.setCode ?? "",
        target.item.kind === "card" ? target.item.finish : "sealed pack",
      ]
        .join(" ")
        .toLowerCase()
        .includes(needle),
    );
    const seenKeys = new Set<string>();
    const combined: BuyOrderTarget[] = [];
    for (const target of localMatches) {
      const key =
        target.item.kind === "card"
          ? `${target.item.name.toLowerCase()}::${(target.item.setCode ?? target.item.setName).toLowerCase()}::${target.item.finish.toLowerCase()}`
          : target.assetId;
      seenKeys.add(key);
      combined.push(target);
    }
    for (const target of catalogSearch.results) {
      const key =
        target.item.kind === "card"
          ? `${target.item.name.toLowerCase()}::${(target.item.setCode ?? target.item.setName).toLowerCase()}::${target.item.finish.toLowerCase()}`
          : target.assetId;
      if (seenKeys.has(key)) continue;
      seenKeys.add(key);
      combined.push(target);
    }
    return combined;
  }, [buyTargets, catalogSearch.results, needle]);

  useEffect(() => {
    setVisibleBuyCount(32);
  }, [query, mode]);

  const visibleBuy = useMemo(
    () => shownBuy.slice(0, visibleBuyCount),
    [shownBuy, visibleBuyCount],
  );

  const chosenSell =
    held?.asset ??
    listable.find((asset) => asset.id === chosenId) ??
    shownSell[0] ??
    null;
  const chosenBuy =
    shownBuy.find((target) => target.assetId === chosenId) ??
    shownBuy[0] ??
    null;

  const shownStage = held ? "terms" : stage;
  const effectiveMode = held ? "sell" : mode;
  const activeItem =
    effectiveMode === "sell"
      ? (chosenSell?.item ?? null)
      : (chosenBuy?.item ?? null);
  const activeAssetId =
    effectiveMode === "sell"
      ? (chosenSell?.id ?? null)
      : (chosenBuy?.assetId ?? null);

  const available = chosenSell?.available ?? 0;
  const activeQty = held
    ? held.quantity
    : effectiveMode === "sell"
      ? Math.max(1, Math.min(Math.max(1, available), quantity))
      : Math.max(1, quantity);

  const parsedUnit = readWhole(unitPrice);
  const unitInvalid =
    parsedUnit === "invalid" || parsedUnit === null || parsedUnit < 1;
  const grossTotal = held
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
    setBuyError(null);
    setStage("pick");
  };

  const enterTerms = (id: string) => {
    setChosenId(id);
    setQuantity(1);
    setTouched(false);
    setBuyError(null);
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
    setBuyError(null);
    try {
      const res = await onPlaceBuyOrder({
        assetId: chosenBuy.assetId,
        quantity: activeQty,
        unitPriceCoins: parsedUnit,
      });
      if (res.ok) {
        onClose();
      } else {
        setBuyError(res.message);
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
      title="New listing"
      chrome="bare"
      className={dialogClass}
      busy={isFrozen}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (isFrozen) return;
        if (stageKind === "rejected") onDismissRejection();
        onClose();
      }}
    >
      {shownStage === "intent" ? (
        <div className={s.intentBody}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>New listing</h3>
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
                if (effectiveMode !== "buy") return;
                const el = event.currentTarget;
                if (el.scrollHeight - el.scrollTop - el.clientHeight < 180) {
                  if (visibleBuyCount < shownBuy.length) {
                    setVisibleBuyCount((c) => Math.min(shownBuy.length, c + 32));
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
                ) : shownSell.length > 0 ? (
                  shownSell.map((asset) => {
                    const selected = chosenSell?.id === asset.id;
                    const special =
                      asset.item.kind === "card" &&
                      isSpecialFinish(asset.item.finish);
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
                              {listingName(asset.item)}
                            </span>
                            {special && asset.item.kind === "card" && (
                              <span className={s.foilPill}>
                                {asset.item.finish}
                              </span>
                            )}
                          </span>
                          <span className={s.myMarketRowMeta}>
                            {asset.item.kind === "card"
                              ? (asset.item.setCode ?? asset.item.setName)
                              : asset.item.setName}
                          </span>
                        </span>
                        <span className={s.modalPickerEnd}>
                          {formatQuantity(asset.item.kind, asset.available)}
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
                  const special =
                    target.item.kind === "card" &&
                    isSpecialFinish(target.item.finish);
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
                            {listingName(target.item)}
                          </span>
                          {special && target.item.kind === "card" && (
                            <span className={s.foilPill}>
                              {target.item.finish}
                            </span>
                          )}
                        </span>
                        <span className={s.myMarketRowMeta}>
                          {target.item.kind === "card"
                            ? (target.item.setCode ?? target.item.setName)
                            : target.item.setName}
                        </span>
                      </span>
                      <span className={s.modalPickerEnd}>
                        {target.referenceUnitPrice !== null ? (
                          <>
                            {target.referenceUnitPrice.toLocaleString("en-US")}
                            <img className={s.inlineCoin} src={COIN} alt="" />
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
            {!held && (
              <div className={s.splitTopNav}>
                <button
                  type="button"
                  className={s.splitBackBtn}
                  disabled={isFrozen}
                  onClick={() => setStage("pick")}
                >
                  <ChevronLeft aria-hidden="true" />
                  Back
                </button>
              </div>
            )}

            <div className={s.splitHeader}>
              <h3 className={s.splitTitle}>{listingName(activeItem)}</h3>
              <p className={s.splitSubtitle}>
                {effectiveMode === "sell" ? (
                  activeItem.kind === "card" ? (
                    `${activeItem.setCode ?? activeItem.setName} · ${formatQuantity("card", available)} owned`
                  ) : (
                    `${activeItem.setName} · ${formatQuantity("pack", available)} owned`
                  )
                ) : (
                  <>
                    <span>
                      {activeItem.kind === "card"
                        ? (activeItem.setCode ?? activeItem.setName)
                        : activeItem.setName}
                    </span>
                    {balance !== null && (
                      <>
                        <span>{`· Balance ${balance.toLocaleString("en-US")}`}</span>
                        <img className={s.inlineCoin} src={COIN} alt="" />
                      </>
                    )}
                  </>
                )}
              </p>
            </div>

            {(effectiveMode === "buy" || available > 1) && (
              <div
                className={s.splitStepperLine}
                role="group"
                aria-label="Quantity"
              >
                <span className={s.splitFieldLabel}>Quantity</span>
                <div className={s.splitStepperPill}>
                  <button
                    type="button"
                    className={s.splitStepBtn}
                    aria-label="Decrease quantity"
                    disabled={isFrozen || activeQty <= 1}
                    onClick={() => setQuantity((q) => Math.max(1, q - 1))}
                  >
                    −
                  </button>
                  <span className={s.splitStepValue}>{activeQty}</span>
                  <button
                    type="button"
                    className={s.splitStepBtn}
                    aria-label="Increase quantity"
                    disabled={
                      isFrozen ||
                      (effectiveMode === "sell" && activeQty >= available)
                    }
                    onClick={() =>
                      setQuantity((q) =>
                        effectiveMode === "sell"
                          ? Math.min(available, q + 1)
                          : q + 1,
                      )
                    }
                  >
                    +
                  </button>
                </div>
              </div>
            )}

            <div className={s.splitPriceField}>
              <label
                className={s.splitFieldLabel}
                htmlFor="new-order-unit-price"
              >
                {effectiveMode === "sell" ? "Price each" : "Offer each"}
              </label>
              <div
                className={s.splitPriceInputWrap}
                data-invalid={
                  touched && (unitInvalid || shortOfCoins) ? "true" : undefined
                }
              >
                <input
                  id="new-order-unit-price"
                  className={s.modalPriceInput}
                  inputMode="numeric"
                  placeholder="0"
                  value={
                    held
                      ? String(
                          Math.round(held.total / Math.max(1, held.quantity)),
                        )
                      : unitPrice
                  }
                  disabled={isFrozen}
                  aria-invalid={
                    touched && (unitInvalid || shortOfCoins) ? true : undefined
                  }
                  onChange={(event) => setUnitPrice(event.currentTarget.value)}
                  onBlur={() => setTouched(true)}
                />
                <img className={s.inlineCoin} src={COIN} alt="" />
              </div>

              {sellCrossesBid && topBid !== null && (
                <div className={s.splitAutoCrossPill}>
                  {`Top bid ${topBid.toLocaleString("en-US")}`}
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>· fills immediately</span>
                </div>
              )}

              {buyCrossesAsk && lowestAsk !== null && (
                <div className={s.splitAutoCrossPill}>
                  {`Matches ask ${lowestAsk.toLocaleString("en-US")}`}
                  <img className={s.inlineCoin} src={COIN} alt="" />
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
                        {netProceeds.toLocaleString("en-US")}
                        <img className={s.inlineCoin} src={COIN} alt="" />
                      </>
                    ) : (
                      "—"
                    )
                  ) : grossTotal !== null ? (
                    <>
                      {grossTotal.toLocaleString("en-US")}
                      <img className={s.inlineCoin} src={COIN} alt="" />
                    </>
                  ) : (
                    "—"
                  )}
                </span>
              </div>
            </div>

            {(stageKind === "unconfirmed" || stageKind === "rejected") && (
              <p className={s.modalError} role="status">
                {held?.stage.kind === "rejected"
                  ? held.stage.message
                  : "Listing not confirmed."}
              </p>
            )}
            {buyError && (
              <p className={s.modalError} role="alert">
                {buyError}
              </p>
            )}

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={
                  !isUnconfirmed &&
                  (isFrozen ||
                    (effectiveMode === "sell" && !canTrade) ||
                    (touched && (unitInvalid || shortOfCoins)))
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
                  "Check status"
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
              {!isUnconfirmed && (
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
