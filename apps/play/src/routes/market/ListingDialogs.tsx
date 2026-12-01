import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type ReactElement,
  type RefObject,
} from "react";
import {
  Dialog,
  type ListingItem as SummaryItem,
} from "@spellwake/ui";
import {
  listingName,
  marketplaceFeeCoins,
  type BuyOrder,
  type Listing,
  type ListingItem,
  type Operation,
} from "../../market/listing-sources";
import { CardFace } from "../cards/CardFace";
import { PackWrapper } from "../packs/PackWrapper";
import * as s from "./market.css";

export const COIN = `${import.meta.env.BASE_URL}coin.svg`;

export const isSpecialFinish = (finish: string): boolean =>
  finish.trim().length > 0 && finish.toLowerCase() !== "nonfoil";

export const formatQuantity = (kind: "card" | "pack", qty: number): string =>
  kind === "pack"
    ? `${qty} ${qty === 1 ? "pack" : "packs"}`
    : `${qty} ${qty === 1 ? "copy" : "copies"}`;

/** A listed item's picture: the printed card face (with real foil/3D treatment), or the drawn pack wrapper. */
export function ListingArt({
  item,
  interactiveFoil = false,
  hideFinishTag = false,
}: {
  item: ListingItem;
  interactiveFoil?: boolean;
  hideFinishTag?: boolean;
}): ReactElement {
  return item.kind === "card" ? (
    <CardFace
      url={item.faceUrl}
      name={item.name}
      finish={item.finish}
      interactiveFoil={interactiveFoil}
      hideFinishTag={hideFinishTag}
    />
  ) : (
    <span className={s.packArt}>
      <PackWrapper
        setName={item.setName}
        product={item.product}
        setCode={item.setCode}
        keyArtUrl={item.keyArtUrl ?? null}
      />
    </span>
  );
}

/**
 * Darker left showcase chamber (#07080b) shared by all Two-Tone Split Stage
 * modals. Renders interactive 3D card/pack tilt with a subtle warm glow and
 * pins the warm-gold Foil pill in the top-right corner when applicable.
 */
export function SplitShowcase({
  item,
  caption,
}: {
  item: ListingItem | null;
  caption?: string;
}): ReactElement {
  const artRef = useRef<HTMLDivElement>(null);
  const special = item !== null && item.kind === "card" && isSpecialFinish(item.finish);

  const handlePackMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!item || item.kind !== "pack" || !artRef.current) return;
    const target = artRef.current.querySelector<HTMLElement>("[data-pack-wrapper]");
    if (!target) return;
    const rect = event.currentTarget.getBoundingClientRect();
    const nx = ((event.clientX - rect.left) / Math.max(1, rect.width) - 0.5) * 2;
    const ny = ((event.clientY - rect.top) / Math.max(1, rect.height) - 0.5) * 2;
    target.style.transform = `perspective(760px) rotateY(${(nx * 12).toFixed(2)}deg) rotateX(${(-ny * 9).toFixed(2)}deg) scale(1.03)`;
  };

  const handlePackLeave = () => {
    if (!artRef.current) return;
    const target = artRef.current.querySelector<HTMLElement>("[data-pack-wrapper]");
    if (target) target.style.transform = "";
  };

  return (
    <div
      className={s.splitShowcase}
      onPointerMove={handlePackMove}
      onPointerLeave={handlePackLeave}
    >
      <span className={s.splitShowcaseGlow} aria-hidden="true" />
      {special && item.kind === "card" && (
        <span className={`${s.foilPill} ${s.splitShowcaseFoil}`}>
          {item.finish}
        </span>
      )}
      <div className={s.splitShowcaseArt} ref={artRef}>
        {item ? <ListingArt item={item} interactiveFoil hideFinishTag /> : null}
      </div>
      {caption && <p className={s.splitShowcaseCaption}>{caption}</p>}
    </div>
  );
}

/** The shape the library's listing summary and row take. */
export function summaryItem(item: ListingItem, quantity: number): SummaryItem {
  const base = {
    name: listingName(item),
    quantity,
    artwork: <ListingArt item={item} hideFinishTag />,
  };
  return item.kind === "card"
    ? {
        ...base,
        kind: "card",
        setCode: item.setCode ?? item.setName,
        finish: isSpecialFinish(item.finish) ? item.finish : "",
      }
    : { ...base, kind: "pack" };
}

function ModalItemPreview({
  item,
  meta,
}: {
  item: ListingItem;
  meta: string;
}): ReactElement {
  const special = item.kind === "card" && isSpecialFinish(item.finish);
  return (
    <div className={s.modalItem}>
      <div className={s.modalThumb} aria-hidden="true">
        <ListingArt item={item} hideFinishTag />
      </div>
      <div className={s.modalItemBody}>
        <div className={s.modalItemTitleRow}>
          <h3 className={s.modalItemName}>{listingName(item)}</h3>
          {special && item.kind === "card" && (
            <span className={s.foilPill}>{item.finish}</span>
          )}
        </div>
        <p className={s.modalItemMeta}>{meta}</p>
      </div>
    </div>
  );
}

function StageLine({
  operation,
  unconfirmed,
  blocked,
}: {
  operation: Operation | null;
  unconfirmed: string;
  blocked: string | null;
}): ReactElement | null {
  const stage = operation?.stage;
  const text =
    stage?.kind === "unconfirmed"
      ? unconfirmed
      : stage?.kind === "rejected"
        ? stage.message
        : blocked;
  if (!text) return null;
  return (
    <p className={s.modalError} role="status">
      {text}
    </p>
  );
}

/**
 * Buy now modal: Two-Tone Split Stage confirmation with live 3D showcase,
 * quantity stepper, unit price + total ledger, warm-ivory CTA, and quiet Cancel.
 */
export function BuyDialog({
  open,
  listing,
  initialQuantity,
  operation,
  balance,
  canTrade,
  onBuy,
  onBuyPartial,
  onCheck,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  listing: Listing | null;
  initialQuantity?: number;
  operation: Operation | null;
  balance: number | null;
  canTrade: boolean;
  onBuy: () => void;
  onBuyPartial?: (quantity: number) => void;
  onCheck: () => void;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement | null {
  const last = useRef<Listing | null>(null);
  const current = operation?.kind === "buy" ? operation.listing : listing;
  if (current) last.current = current;
  const shown = current ?? last.current;
  const [chosenQty, setChosenQty] = useState<number>(
    initialQuantity ?? shown?.quantity ?? 1,
  );
  useEffect(() => {
    if (shown) {
      const next = initialQuantity ?? shown.quantity;
      setChosenQty(Math.max(1, Math.min(shown.quantity, next)));
    }
  }, [shown?.id, shown?.quantity, initialQuantity, open]);
  if (!shown) return null;

  const stage = operation?.kind === "buy" ? operation.stage : null;
  const isUnconfirmed = stage?.kind === "unconfirmed";
  const isPending =
    stage?.kind === "pending" || (isUnconfirmed && stage.isChecking);
  const canPartial =
    Boolean(onBuyPartial) &&
    shown.quantity > 1 &&
    shown.total !== null &&
    shown.total % shown.quantity === 0 &&
    stage === null;
  const activeQty = canPartial
    ? Math.max(1, Math.min(shown.quantity, chosenQty))
    : shown.quantity;
  const unitPrice =
    shown.total !== null &&
    shown.quantity > 0 &&
    shown.total % shown.quantity === 0
      ? shown.total / shown.quantity
      : null;
  const activeTotal =
    shown.total !== null
      ? canPartial && unitPrice !== null
        ? unitPrice * activeQty
        : shown.total
      : null;
  const shortOfCoins =
    balance !== null && activeTotal !== null && activeTotal > balance;
  const confirmDisabled =
    !isUnconfirmed &&
    (isPending ||
      shortOfCoins ||
      !canTrade ||
      activeTotal === null ||
      stage?.kind === "rejected");

  const meta =
    shown.item.kind === "card"
      ? `${shown.item.setCode ?? shown.item.setName} · ${shown.quantity} listed`
      : `${shown.item.setName} · ${shown.quantity} listed`;

  return (
    <Dialog
      open={open}
      title={`Buy ${listingName(shown.item)}`}
      chrome="bare"
      className={`${s.splitDialog} ${s.splitDialogNoClose}`}
      busy={isPending || isUnconfirmed}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!isPending && !isUnconfirmed) onClose();
      }}
    >
      <div className={s.splitStageGrid}>
        <SplitShowcase item={shown.item} />

        <div className={s.splitControls}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>{listingName(shown.item)}</h3>
            <p className={s.splitSubtitle}>{meta}</p>
          </div>

          {canPartial && (
            <div className={s.splitStepperSolo} role="group" aria-label="Quantity">
              <div className={s.splitStepperPill}>
                <button
                  type="button"
                  className={s.splitStepBtn}
                  aria-label="Decrease quantity"
                  disabled={activeQty <= 1}
                  onClick={() => setChosenQty((q) => Math.max(1, q - 1))}
                >
                  −
                </button>
                <span className={s.splitStepValue}>{activeQty}</span>
                <button
                  type="button"
                  className={s.splitStepBtn}
                  aria-label="Increase quantity"
                  disabled={activeQty >= shown.quantity}
                  onClick={() =>
                    setChosenQty((q) => Math.min(shown.quantity, q + 1))
                  }
                >
                  +
                </button>
              </div>
              <button
                type="button"
                className={s.splitMaxPill}
                disabled={activeQty === shown.quantity}
                onClick={() => setChosenQty(shown.quantity)}
              >
                Max
              </button>
            </div>
          )}

          <div className={s.splitLedger}>
            {unitPrice !== null && (
              <div className={s.splitLedgerRow}>
                <span>Unit price</span>
                <span className={s.splitLedgerVal}>
                  {unitPrice.toLocaleString("en-US")}
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  <span>/ ea</span>
                </span>
              </div>
            )}
            <div className={s.splitLedgerDivider} aria-hidden="true" />
            <div className={s.splitTotalRow}>
              <span>Total</span>
              <span className={s.splitTotalVal}>
                {activeTotal !== null ? (
                  <>
                    {activeTotal.toLocaleString("en-US")}
                    <img className={s.inlineCoin} src={COIN} alt="" />
                  </>
                ) : (
                  "—"
                )}
              </span>
            </div>
          </div>

          <StageLine
            operation={operation?.kind === "buy" ? operation : null}
            unconfirmed="Purchase not confirmed."
            blocked={
              shortOfCoins
                ? "Not enough available coins."
                : !canTrade
                  ? "Buying is unavailable."
                  : null
            }
          />

          <div className={s.splitFooter}>
            <button
              type="button"
              className={s.splitPrimaryBtn}
              disabled={confirmDisabled}
              onClick={
                isUnconfirmed
                  ? onCheck
                  : () => {
                      if (
                        canPartial &&
                        onBuyPartial &&
                        activeQty < shown.quantity
                      ) {
                        onBuyPartial(activeQty);
                      } else {
                        onBuy();
                      }
                    }
              }
            >
              {isUnconfirmed ? (
                "Check status"
              ) : activeTotal !== null ? (
                <>
                  {`Buy ${activeQty} for ${activeTotal.toLocaleString("en-US")}`}
                  <img className={s.inlineCoinBtn} src={COIN} alt="" />
                </>
              ) : (
                "Buy now"
              )}
            </button>
            {!isUnconfirmed && (
              <button
                type="button"
                className={s.splitCancelLink}
                disabled={isPending}
                onClick={onClose}
              >
                Cancel
              </button>
            )}
          </div>
        </div>
      </div>
    </Dialog>
  );
}

/**
 * Sell now modal: Two-Tone Split Stage confirmation with Offer / 3% fee /
 * You receive ledger, warm-ivory `Sell N for X` CTA, and quiet text Cancel.
 */
export function SellToBuyOrderDialog({
  open,
  order,
  onSell,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  order: BuyOrder | null;
  onSell: (
    order: BuyOrder,
    quantity: number,
  ) => Promise<{ ok: true } | { ok: false; message: string }>;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement | null {
  const last = useRef<BuyOrder | null>(null);
  if (order) last.current = order;
  const shown = order ?? last.current;
  const [qty, setQty] = useState(1);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setQty(1);
    setPending(false);
    setError(null);
  }, [open, shown?.id]);

  if (!shown) return null;
  const activeQty = Math.max(1, Math.min(shown.quantity, qty));
  const gross = activeQty * shown.unitPriceCoins;
  const fee = marketplaceFeeCoins(activeQty, gross);
  const netPayout = gross - fee;
  const meta =
    shown.item.kind === "card"
      ? `${shown.item.setCode ?? shown.item.setName} · ${shown.quantity} requested`
      : `${shown.item.setName} · ${shown.quantity} requested`;

  const submit = async () => {
    setPending(true);
    setError(null);
    try {
      const res = await onSell(shown, activeQty);
      if (res.ok) {
        onClose();
      } else {
        setError(res.message);
      }
    } finally {
      setPending(false);
    }
  };

  return (
    <Dialog
      open={open}
      title={`Sell ${listingName(shown.item)}`}
      chrome="bare"
      className={`${s.splitDialog} ${s.splitDialogNoClose}`}
      busy={pending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!pending) onClose();
      }}
    >
      <div className={s.splitStageGrid}>
        <SplitShowcase item={shown.item} />

        <div className={s.splitControls}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>{listingName(shown.item)}</h3>
            <p className={s.splitSubtitle}>{meta}</p>
          </div>

          {shown.quantity > 1 && (
            <div
              className={s.splitStepperSolo}
              role="group"
              aria-label="Sell quantity"
            >
              <div className={s.splitStepperPill}>
                <button
                  type="button"
                  className={s.splitStepBtn}
                  aria-label="Decrease sell quantity"
                  disabled={pending || activeQty <= 1}
                  onClick={() => setQty((q) => Math.max(1, q - 1))}
                >
                  −
                </button>
                <span className={s.splitStepValue}>{activeQty}</span>
                <button
                  type="button"
                  className={s.splitStepBtn}
                  aria-label="Increase sell quantity"
                  disabled={pending || activeQty >= shown.quantity}
                  onClick={() =>
                    setQty((q) => Math.min(shown.quantity, q + 1))
                  }
                >
                  +
                </button>
              </div>
              <button
                type="button"
                className={s.splitMaxPill}
                disabled={pending || activeQty === shown.quantity}
                onClick={() => setQty(shown.quantity)}
              >
                Max
              </button>
            </div>
          )}

          <div className={s.splitLedger}>
            <div className={s.splitLedgerRow}>
              <span>Offer</span>
              <span className={s.splitLedgerVal}>
                {gross.toLocaleString("en-US")}
                <img className={s.inlineCoin} src={COIN} alt="" />
              </span>
            </div>
            {fee > 0 && (
              <div className={s.splitLedgerRow}>
                <span>3% fee</span>
                <span>{`-${fee.toLocaleString("en-US")}`}</span>
              </div>
            )}
            <div className={s.splitLedgerDivider} aria-hidden="true" />
            <div className={s.splitTotalRow}>
              <span>You receive</span>
              <span className={s.splitTotalVal}>
                {netPayout.toLocaleString("en-US")}
                <img className={s.inlineCoin} src={COIN} alt="" />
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
              disabled={pending}
              onClick={() => void submit()}
            >
              {`Sell ${activeQty} for ${netPayout.toLocaleString("en-US")}`}
              <img className={s.inlineCoinBtn} src={COIN} alt="" />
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
    </Dialog>
  );
}

/** Cancel listing?: asks first, then holds open like Buy until the outcome is known. */
export function CancelDialog({
  open,
  listing,
  operation,
  onCancelListing,
  onCheck,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  listing: Listing | null;
  operation: Operation | null;
  onCancelListing: () => void;
  onCheck: () => void;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement | null {
  const last = useRef<Listing | null>(null);
  const current = operation?.kind === "cancel" ? operation.listing : listing;
  if (current) last.current = current;
  const shown = current ?? last.current;
  if (!shown) return null;

  const stage = operation?.kind === "cancel" ? operation.stage : null;
  const isUnconfirmed = stage?.kind === "unconfirmed";
  const isPending =
    stage?.kind === "pending" || (isUnconfirmed && stage.isChecking);
  const meta =
    shown.item.kind === "card"
      ? `${shown.item.setCode ?? shown.item.setName} · ${formatQuantity("card", shown.quantity)}`
      : `${shown.item.setName} · ${formatQuantity("pack", shown.quantity)}`;

  return (
    <Dialog
      open={open}
      title="Cancel listing"
      size="standard"
      busy={isPending || isUnconfirmed}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!isPending && !isUnconfirmed) onClose();
      }}
      actions={
        <div className={s.modalActions}>
          {!isUnconfirmed && (
            <button
              type="button"
              className={s.modalBtnSecondary}
              disabled={isPending}
              onClick={onClose}
            >
              Keep listing
            </button>
          )}
          <button
            type="button"
            className={isUnconfirmed ? s.modalBtnPrimary : s.modalBtnDanger}
            disabled={isPending || (!isUnconfirmed && stage?.kind === "rejected")}
            onClick={isUnconfirmed ? onCheck : onCancelListing}
          >
            {isUnconfirmed ? "Check status" : "Cancel listing"}
          </button>
        </div>
      }
    >
      <div className={s.modalBody}>
        <ModalItemPreview item={shown.item} meta={meta} />
        <p className={s.modalHint}>
          Your items will return to your collection and the listing will be
          removed from the market.
        </p>
        <StageLine
          operation={operation?.kind === "cancel" ? operation : null}
          unconfirmed="Cancellation not confirmed."
          blocked={null}
        />
      </div>
    </Dialog>
  );
}
