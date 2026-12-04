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
  readWhole,
  type ListingItem,
} from "../../market/listing-sources";
import { SetBadge } from "../../components/SetBadge";
import { COIN, isSpecialFinish, ListingArt, SplitShowcase } from "./ListingDialogs";
import * as s from "./market.css";

export type BuyOrderTarget = {
  assetId: string;
  item: ListingItem;
  referenceUnitPrice: number | null;
  highestBidPrice?: number | null;
  /** Lightweight small thumbnail URL for fast infinite-scroll picker rows. */
  thumbUrl?: string | null;
};

/**
 * Place bid modal: Two-Tone Split Stage with live 3D showcase, quiet
 * red-outline validation, 1-tap Beat bid / Match ask chips, no "0% fee"
 * clutter, warm-ivory `Place bid` CTA, and quiet text-only Cancel.
 */
export function BuyOrderDialog({
  open,
  targets,
  initialAssetId,
  balance,
  lowestAsk,
  highestBid,
  onPlace,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  targets: readonly BuyOrderTarget[];
  initialAssetId?: string | null;
  balance: number | null;
  lowestAsk?: number | null;
  highestBid?: number | null;
  onPlace: (input: {
    assetId: string;
    quantity: number;
    unitPriceCoins: number;
  }) => Promise<{ ok: true; orderId: string } | { ok: false; message: string }>;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const [stage, setStage] = useState<"pick" | "terms">("pick");
  const [fromPicker, setFromPicker] = useState(true);
  const [query, setQuery] = useState("");
  const pickerListRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(pickerListRef, query);
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [quantity, setQuantity] = useState(1);
  const [unitPrice, setUnitPrice] = useState("");
  const [touched, setTouched] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    const preselected = initialAssetId
      ? (targets.find((t) => t.assetId === initialAssetId) ?? null)
      : null;
    setStage(preselected ? "terms" : "pick");
    setFromPicker(!preselected);
    setQuery("");
    setChosenId(preselected?.assetId ?? targets[0]?.assetId ?? null);
    setQuantity(1);
    const activeBid = highestBid ?? preselected?.highestBidPrice ?? null;
    const activeAsk = lowestAsk ?? preselected?.referenceUnitPrice ?? null;
    const defaultPrice =
      activeBid !== null
        ? activeAsk !== null && activeBid + 1 >= activeAsk
          ? activeBid
          : activeBid + 1
        : activeAsk !== null
          ? Math.max(1, Math.round(activeAsk * 0.9))
          : null;
    setUnitPrice(defaultPrice !== null ? String(defaultPrice) : "");
    setTouched(false);
    setPending(false);
    setError(null);
  }, [open, initialAssetId, targets, highestBid, lowestAsk]);

  const needle = query.trim().toLowerCase();
  const shown = useMemo(
    () =>
      targets.filter((target) =>
        [
          listingName(target.item),
          target.item.setName,
          target.item.setCode ?? "",
        ]
          .join(" ")
          .toLowerCase()
          .includes(needle),
      ),
    [targets, needle],
  );
  const chosen = targets.find((t) => t.assetId === chosenId) ?? shown[0] ?? null;

  const effectiveAsk = lowestAsk ?? chosen?.referenceUnitPrice ?? null;
  const effectiveBid = highestBid ?? chosen?.highestBidPrice ?? null;

  const unit = readWhole(unitPrice);
  const unitInvalid = unit === "invalid" || unit === null || unit < 1;
  const totalCoins = quantity >= 1 && !unitInvalid ? quantity * unit : null;
  const shortOfCoins =
    totalCoins !== null && balance !== null && totalCoins > balance;
  const crossesAsk =
    !unitInvalid && effectiveAsk !== null && unit >= effectiveAsk;
  const showBeatBidChip =
    effectiveBid !== null &&
    (effectiveAsk === null || effectiveBid + 1 < effectiveAsk) &&
    (unitInvalid || unit !== effectiveBid + 1);
  const showMatchAskChip =
    effectiveAsk !== null && (unitInvalid || unit < effectiveAsk);

  const submit = async () => {
    if (!chosen || unitInvalid || shortOfCoins || !totalCoins) {
      setTouched(true);
      return;
    }
    setPending(true);
    setError(null);
    try {
      const result = await onPlace({
        assetId: chosen.assetId,
        quantity,
        unitPriceCoins: unit,
      });
      if (result.ok) {
        onClose();
      } else {
        setError(result.message);
      }
    } finally {
      setPending(false);
    }
  };

  const subtitle = chosen ? (
    <>
      <span>{listingName(chosen.item)}</span>
      <span>·</span>
      <SetBadge
        setCode={chosen.item.setCode}
        setName={chosen.item.setName}
        variant="full"
        size="sm"
      />
    </>
  ) : null;

  return (
    <Dialog
      open={open}
      title="Place bid"
      chrome="bare"
      className={
        stage === "pick"
          ? s.splitDialogWide
          : `${s.splitDialog} ${s.splitDialogNoClose}`
      }
      busy={pending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!pending) onClose();
      }}
    >
      {stage === "pick" ? (
        <div className={s.splitStageGrid}>
          <SplitShowcase item={chosen?.item ?? null} />
          <div className={s.splitControls}>
            <div className={s.splitHeader}>
              <h3 className={s.splitTitle}>Select product</h3>
            </div>

            <div className={s.modalPickerSearch}>
              <TextField
                type="search"
                label="Search market items"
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
              aria-label="Available market assets"
            >
              {shown.length > 0 ? (
                shown.map((target) => {
                  const selected = chosen?.assetId === target.assetId;
                  const special =
                    target.item.kind === "card" &&
                    isSpecialFinish(target.item.finish);
                  return (
                    <button
                      key={target.assetId}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      className={s.modalPickerRow}
                      onClick={() => setChosenId(target.assetId)}
                      onDoubleClick={() => {
                        setChosenId(target.assetId);
                        const nextPrice =
                          target.highestBidPrice != null
                            ? target.highestBidPrice + 1
                            : target.referenceUnitPrice;
                        if (nextPrice) setUnitPrice(String(nextPrice));
                        setStage("terms");
                      }}
                    >
                      <span className={s.modalPickerThumb} aria-hidden="true">
                        <ListingArt item={target.item} hideFinishTag />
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
                          <SetBadge
                            setCode={target.item.setCode}
                            setName={target.item.setName}
                            size="sm"
                          />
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
                  <EmptyState title="No matching items." />
                </div>
              )}
            </div>

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={!chosen}
                onClick={() => {
                  if (!chosen) return;
                  if (unitPrice === "") {
                    const nextPrice =
                      chosen.highestBidPrice != null
                        ? chosen.highestBidPrice + 1
                        : chosen.referenceUnitPrice;
                    if (nextPrice) setUnitPrice(String(nextPrice));
                  }
                  setStage("terms");
                }}
              >
                Continue
              </button>
            </div>
          </div>
        </div>
      ) : chosen ? (
        <div className={s.splitStageGrid}>
          <SplitShowcase item={chosen.item} />

          <div className={s.splitControls}>
            {fromPicker && (
              <div className={s.splitTopNav}>
                <button
                  type="button"
                  className={s.splitBackBtn}
                  disabled={pending}
                  onClick={() => setStage("pick")}
                >
                  <ChevronLeft aria-hidden="true" />
                  Back
                </button>
              </div>
            )}

            <div className={s.splitHeader}>
              <h3 className={s.splitTitle}>Place bid</h3>
              <p className={s.splitSubtitle}>{subtitle}</p>
            </div>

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
                  disabled={pending || quantity <= 1}
                  onClick={() => setQuantity((q) => Math.max(1, q - 1))}
                >
                  −
                </button>
                <span className={s.splitStepValue}>{quantity}</span>
                <button
                  type="button"
                  className={s.splitStepBtn}
                  aria-label="Increase quantity"
                  disabled={pending}
                  onClick={() => setQuantity((q) => q + 1)}
                >
                  +
                </button>
              </div>
            </div>

            <div className={s.splitPriceField}>
              <label
                className={s.splitFieldLabel}
                htmlFor="buy-order-unit-price"
              >
                Offer each
              </label>
              <div
                className={s.splitPriceInputWrap}
                data-invalid={
                  touched && (unitInvalid || shortOfCoins) ? "true" : undefined
                }
              >
                <input
                  id="buy-order-unit-price"
                  className={s.modalPriceInput}
                  inputMode="numeric"
                  placeholder="0"
                  value={unitPrice}
                  disabled={pending}
                  aria-invalid={
                    touched && (unitInvalid || shortOfCoins) ? true : undefined
                  }
                  onChange={(event) => setUnitPrice(event.currentTarget.value)}
                  onBlur={() => setTouched(true)}
                />
                <img className={s.inlineCoin} src={COIN} alt="" />
              </div>

              {(showBeatBidChip || showMatchAskChip) && (
                <div className={s.splitQuickChips}>
                  {showBeatBidChip && effectiveBid !== null && (
                    <button
                      type="button"
                      className={s.splitQuickChip}
                      disabled={pending}
                      onClick={() => setUnitPrice(String(effectiveBid + 1))}
                    >
                      {`Beat bid ${(effectiveBid + 1).toLocaleString("en-US")}`}
                    </button>
                  )}
                  {showMatchAskChip && effectiveAsk !== null && (
                    <button
                      type="button"
                      className={s.splitQuickChip}
                      disabled={pending}
                      onClick={() => setUnitPrice(String(effectiveAsk))}
                    >
                      {`Match ask ${effectiveAsk.toLocaleString("en-US")}`}
                    </button>
                  )}
                </div>
              )}

              {crossesAsk && effectiveAsk !== null && (
                <div className={s.splitAutoCrossPill}>
                  {`Matches ask ${effectiveAsk.toLocaleString("en-US")}`}
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>· fills immediately</span>
                </div>
              )}
            </div>

            <div className={s.splitLedger}>
              <div className={s.splitLedgerDivider} aria-hidden="true" />
              <div className={s.splitTotalRow}>
                <span>Total</span>
                <span className={s.splitTotalVal}>
                  {totalCoins !== null ? (
                    <>
                      {totalCoins.toLocaleString("en-US")}
                      <img className={s.inlineCoin} src={COIN} alt="" />
                    </>
                  ) : (
                    "—"
                  )}
                </span>
              </div>
            </div>

            {error && (
              <p className={s.modalError} role="alert">
                {error}
              </p>
            )}

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={pending || (touched && (unitInvalid || shortOfCoins))}
                onClick={() => void submit()}
              >
                {totalCoins !== null ? (
                  <>
                    {`Place bid · ${totalCoins.toLocaleString("en-US")}`}
                    <img className={s.inlineCoinBtn} src={COIN} alt="" />
                  </>
                ) : (
                  "Place bid"
                )}
              </button>
              <button
                type="button"
                className={s.splitCancelLink}
                disabled={pending}
                onClick={onClose}
              >
                Cancel
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </Dialog>
  );
}
