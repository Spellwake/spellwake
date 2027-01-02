import {
  useMemo,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import { formatCoinText } from "../../lib/coin-text";
import { friendlyErrorMessage } from "../../lib/friendly-errors";
import { ChevronLeft } from "@spellwake/ui/icons";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  QuantityStepper,
  TextField,
  toast,
} from "@spellwake/ui";
import {
  displayListingName,
  readWhole,
  type ListingItem,
} from "../../market/listing-sources";
import { BidProductRow } from "./BidProductRow";
import {
  VirtualPickerList,
  type VirtualPickerEntry,
} from "./VirtualPickerList";
import { SetBadge } from "../../components/SetBadge";
import { COIN, SplitShowcase } from "./ListingDialogs";
import {
  type BuyOrderTarget,
  compareListingItems,
  formatDisplayTreatment,
  initialBidPrice,
  priceBand,
  productGroupLabel,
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

/** The left chamber of a Market dialog: the item, named at its foot. */
export function ItemShowcase({
  item,
}: {
  item: ListingItem | null;
}): ReactElement {
  const treatment =
    item?.kind === "card" ? formatDisplayTreatment(item.finish) : null;
  const name = item ? displayListingName(item) : "";
  return (
    <div className={s.splitPane}>
      <SplitShowcase item={item} />
      {item && (
        <div className={s.splitIdentity}>
          <div className={s.splitIdentityTitle} title={name}>
            {name}
          </div>
          <div className={s.splitIdentityMeta}>
            <SetBadge
              setCode={item.setCode}
              setName={item.setName}
              variant="full"
              size="sm"
            />
            {treatment && <span>{`· ${treatment}`}</span>}
          </div>
        </div>
      )}
    </div>
  );
}

/** What this step of a Market dialog is, with the way back where there is one. */
export function StepHeader({
  title,
  titleClassName,
  children,
  backLabel = "Back",
  backDisabled = false,
  onBack,
}: {
  title: string;
  titleClassName?: string;
  children?: ReactNode;
  backLabel?: string;
  backDisabled?: boolean;
  onBack?: (() => void) | undefined;
}): ReactElement {
  return (
    <div className={s.splitHeaderRow}>
      {onBack && (
        <button
          type="button"
          className={s.splitBackBtn}
          aria-label={backLabel}
          title={backLabel}
          disabled={backDisabled}
          onClick={onBack}
        >
          <ChevronLeft aria-hidden="true" />
        </button>
      )}
      <div className={s.splitHeader}>
        <h3
          className={
            titleClassName ? `${s.splitTitle} ${titleClassName}` : s.splitTitle
          }
        >
          {title}
        </h3>
        {children}
      </div>
    </div>
  );
}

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
    return targets
      .filter((target) => matches(target.item))
      .sort((a, b) => compareListingItems(a.item, b.item));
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
          formatCoinText(
            friendlyErrorMessage(result.message, "Couldn’t place bid."),
          ),
        );
      }
    } finally {
      setPending(false);
    }
  };

  return (
    <Dialog
      open={open}
      title="Place bid"
      chrome="bare"
      showCloseButton={stage !== "terms"}
      className={s.splitDialog}
      busy={pending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!pending) onClose();
      }}
    >
      {stage === "pick" ? (
        <div className={s.splitStageGrid}>
          <ItemShowcase item={chosen?.item ?? null} />
          <div className={s.splitControls}>
            <StepHeader title="Select item" />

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

            <VirtualPickerList
              resetKey={query}
              ariaLabel="Available market assets"
              entries={shown.flatMap<VirtualPickerEntry>((target, index) => {
                const prevKind = index > 0 ? shown[index - 1]!.item.kind : null;
                const itemEntry: VirtualPickerEntry = {
                  kind: "item",
                  key: target.assetId,
                  render: () => (
                    <BidProductRow
                      target={target}
                      selected={chosen?.assetId === target.assetId}
                      onSelect={() => setSelection(target)}
                      onConfirm={() => enterTerms(target)}
                    />
                  ),
                };
                return target.item.kind !== prevKind
                  ? [
                      {
                        kind: "group",
                        key: `bid-group-${target.item.kind}`,
                        label: productGroupLabel(target.item.kind),
                      },
                      itemEntry,
                    ]
                  : [itemEntry];
              })}
              empty={
                <div className={s.myMarketEmpty}>
                  <EmptyState title="No matching items." />
                </div>
              }
            />

            <div className={s.splitFooter}>
              <ActionButton
                emphasis="primary"
                treatment="form"
                className={s.splitAction}
                disabled={!chosen}
                onClick={() => chosen && enterTerms(chosen)}
              >
                Continue
              </ActionButton>
            </div>
          </div>
        </div>
      ) : chosen ? (
        <div className={s.splitStageGrid}>
          <ItemShowcase item={chosen.item} />

          <div className={s.splitControls}>
            <StepHeader
              title="Place bid"
              backDisabled={pending}
              onBack={fromPicker ? () => setStage("pick") : undefined}
            />

            <div className={s.splitFields}>
              <QuantityStepper
                label="Quantity"
                ariaLabel="Quantity"
                size="lg"
                value={quantity}
                min={1}
                disabled={pending}
                onChange={setQuantity}
              />

              <div className={s.splitPriceGroup}>
                <TextField
                  id="buy-order-unit-price"
                  label="Offer each"
                  className={s.splitPriceField}
                  leading={<img className={s.inlineCoin} src={COIN} alt="" />}
                  format="integer"
                  min={1}
                  maxDigits={9}
                  autoComplete="off"
                  placeholder="0"
                  value={unitPrice}
                  disabled={pending}
                  {...(outOfBand && restrictedBand
                    ? {
                        error: `Allowed: ${restrictedBand.min.toLocaleString("en-US")}–${restrictedBand.max.toLocaleString("en-US")}`,
                      }
                    : {})}
                  aria-invalid={
                    outOfBand || (touched && (unitInvalid || shortOfCoins))
                      ? true
                      : undefined
                  }
                  onValueChange={setUnitPrice}
                  onBlur={() => setTouched(true)}
                />

                <div className={`${s.splitPriceAside} ${s.splitPriceQuotes}`}>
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
                  {!outOfBand && crossesAsk && effectiveAsk !== null && (
                    <div className={s.splitAutoCross}>
                      <span>Matches ask</span>
                      <img className={s.inlineCoin} src={COIN} alt="" />
                      <span>{effectiveAsk.toLocaleString("en-US")}</span>
                      <span>· fills immediately</span>
                    </div>
                  )}
                </div>
              </div>

              <div className={s.splitLedger}>
                {balance !== null && (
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
                  <span>Total</span>
                  <CoinAmount
                    amount={totalCoins}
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
                pending={pending}
                pendingPlacement="start"
                disabled={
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
              </ActionButton>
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
