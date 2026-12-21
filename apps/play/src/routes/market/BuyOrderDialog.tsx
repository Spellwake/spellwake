import {
  useMemo,
  useRef,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { friendlyErrorMessage } from "../../lib/friendly-errors";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { ChevronLeft } from "@spellwake/ui/icons";
import {
  Dialog,
  EmptyState,
  QuantityStepper,
  TextField,
  toast,
} from "@spellwake/ui";
import { listingName, readWhole } from "../../market/listing-sources";
import { BidProductRow } from "./BidProductRow";
import { SetBadge } from "../../components/SetBadge";
import { COIN, SplitShowcase } from "./ListingDialogs";
import {
  type BuyOrderTarget,
  initialBidPrice,
  priceBand,
  productMatcher,
  suggestedOffer,
} from "./order-draft";
import * as s from "./market.css";

export type { BuyOrderTarget } from "./order-draft";

type BuyOrderProps = {
  open: boolean;
  targets: readonly BuyOrderTarget[];
  initialAssetId?: string | null;
  balance: number | null;
  lowestAsk?: number | null;
  highestBid?: number | null;
  tradeRestricted?: boolean;
  onPlace: (input: {
    assetId: string;
    quantity: number;
    unitPriceCoins: number;
  }) => Promise<{ ok: true; orderId: string } | { ok: false; message: string }>;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
};

export function BuyOrderDialog(props: BuyOrderProps): ReactElement | null {
  // A fresh draft belongs to each opening, not each quote update.
  return props.open ? <BidDraft {...props} /> : null;
}

function BidDraft({
  open,
  targets,
  initialAssetId,
  balance,
  lowestAsk,
  highestBid,
  tradeRestricted = false,
  onPlace,
  onClose,
  returnFocusRef,
}: BuyOrderProps): ReactElement {
  const [initial] = useState(() =>
    targets.find((target) => target.assetId === initialAssetId),
  );
  const [stage, setStage] = useState<"pick" | "terms">(
    initial ? "terms" : "pick",
  );
  const fromPicker = !initial;
  const [query, setQuery] = useState("");
  const pickerListRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(pickerListRef, query);
  const [selection, setSelection] = useState(initial);
  const chosenId = selection?.assetId;
  const [quantity, setQuantity] = useState(1);
  const [unitPrice, setUnitPrice] = useState(() =>
    initialBidPrice(
      highestBid ?? initial?.highestBidPrice,
      lowestAsk ?? initial?.referenceUnitPrice,
    ),
  );
  const [touched, setTouched] = useState(false);
  const [pending, setPending] = useState(false);

  const shown = useMemo(() => {
    const matches = productMatcher(query);
    return targets.filter((target) => matches(target.item));
  }, [targets, query]);
  const current = targets.find((target) => target.assetId === chosenId);
  const chosen =
    stage === "pick"
      ? (shown.find((target) => target.assetId === chosenId) ?? shown[0])
      : (current ?? selection);

  function enterTerms(target: BuyOrderTarget) {
    setSelection(target);
    setQuantity(1);
    setTouched(false);
    setUnitPrice(suggestedOffer(target));
    setStage("terms");
  }

  const sameAsset = chosen?.assetId === initialAssetId;
  const effectiveAsk =
    (sameAsset ? lowestAsk : null) ?? chosen?.referenceUnitPrice ?? null;
  const effectiveBid =
    (sameAsset ? highestBid : null) ?? chosen?.highestBidPrice ?? null;

  const unit = readWhole(unitPrice);
  const unitInvalid = unit === "invalid" || unit === null || unit < 1;
  const refPrice = effectiveAsk ?? effectiveBid;
  const restrictedBand = priceBand(tradeRestricted, refPrice);
  const outOfBand =
    !unitInvalid &&
    restrictedBand !== null &&
    (unit < restrictedBand.min || unit > restrictedBand.max);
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
    if (
      pending ||
      !current ||
      !chosen ||
      unitInvalid ||
      shortOfCoins ||
      outOfBand ||
      !totalCoins
    ) {
      setTouched(true);
      return;
    }
    setPending(true);
    try {
      const result = await onPlace({
        assetId: chosen.assetId,
        quantity,
        unitPriceCoins: unit,
      });
      if (result.ok) {
        onClose();
      } else {
        toast.error(
          friendlyErrorMessage(result.message, "Couldn’t place bid."),
        );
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
      showCloseButton={stage !== "terms"}
      className={stage === "pick" ? s.splitDialogWide : s.splitDialog}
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
                data-autofocus=""
              />
            </div>

            <div
              ref={pickerListRef}
              className={s.splitPickerList}
              role="listbox"
              aria-label="Available market assets"
            >
              {shown.length > 0 ? (
                shown.map((target) => (
                  <BidProductRow
                    key={target.assetId}
                    target={target}
                    selected={chosen?.assetId === target.assetId}
                    onSelect={() => setSelection(target)}
                    onConfirm={() => enterTerms(target)}
                  />
                ))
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
                onClick={() => chosen && enterTerms(chosen)}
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

            <QuantityStepper
              label="Quantity"
              ariaLabel="Quantity"
              treatment="pill"
              value={quantity}
              min={1}
              disabled={pending}
              onChange={setQuantity}
            />

            <div className={s.splitPriceField}>
              <div className={s.splitFieldLabelRow}>
                <label
                  className={s.splitFieldLabel}
                  htmlFor="buy-order-unit-price"
                >
                  Offer each
                </label>
                {outOfBand && restrictedBand && (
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
                  id="buy-order-unit-price"
                  className={s.modalPriceInput}
                  inputMode="numeric"
                  placeholder="0"
                  value={unitPrice}
                  disabled={pending}
                  aria-invalid={
                    outOfBand || (touched && (unitInvalid || shortOfCoins))
                      ? true
                      : undefined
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

              {!outOfBand && crossesAsk && effectiveAsk !== null && (
                <div className={s.splitAutoCrossPill}>
                  <span>Matches ask</span>
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>{effectiveAsk.toLocaleString("en-US")}</span>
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
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      {totalCoins.toLocaleString("en-US")}
                    </>
                  ) : (
                    "—"
                  )}
                </span>
              </div>
            </div>

            <div className={s.splitFooter}>
              <button
                type="button"
                className={s.splitPrimaryBtn}
                disabled={
                  pending ||
                  !current ||
                  outOfBand ||
                  unitInvalid ||
                  shortOfCoins ||
                  totalCoins === null
                }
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
