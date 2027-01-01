import {
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import {
  CoinAmount,
  Dialog,
  QuantityStepper,
  SplitStageBackdrop,
  toast,
} from "@spellwake/ui";
import { LoaderCircle } from "@spellwake/ui/icons";
import { formatCoinText } from "../../lib/coin-text";
import { friendlyErrorMessage } from "../../lib/friendly-errors";
import { SealedPreviewStage } from "../../components/stage";
import {
  displayListingName,
  listingName,
  marketplaceFeeCoins,
  type BuyOrder,
  type Listing,
  type ListingItem,
  type Operation,
} from "../../market/listing-sources";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
} from "@spellwake/sealed-products";
import { SetBadge } from "../../components/SetBadge";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { toArtCropUrl } from "../../data/scryfall-images";
import { CardFace } from "../cards/CardFace";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { useSetShowcaseArt } from "../packs/pack-assets";
import { SealedProductStill } from "../packs/SealedProductStill";
import { formatDisplayTreatment } from "./order-draft";
import * as s from "./market.css";

import { COIN_ICON_SRC } from "../../lib/coin-asset";

export const COIN = COIN_ICON_SRC;

export { formatDisplayTreatment };

export const isSpecialFinish = (finish: string): boolean =>
  formatDisplayTreatment(finish) !== null;

export const formatQuantity = (kind: "card" | "pack", qty: number): string =>
  kind === "pack"
    ? `${qty} ${qty === 1 ? "pack" : "packs"}`
    : `${qty} ${qty === 1 ? "copy" : "copies"}`;

function PackListingArt({
  item,
  interactiveFoil,
  eager = false,
}: {
  item: Extract<ListingItem, { kind: "pack" }>;
  interactiveFoil: boolean;
  eager?: boolean;
}): ReactElement {
  const productLine = classifyMtgjsonProductLine(
    undefined,
    undefined,
    item.product,
  );
  const modelKind = resolveSealedModelKind(productLine, item.product);
  if (interactiveFoil) {
    return (
      <span className={s.packArt}>
        <SealedPreviewStage
          setCode={item.setCode ?? "MTG"}
          setName={item.setName}
          title={item.product}
          productLine={productLine}
          modelKind={modelKind}
          artUrl={item.keyArtUrl ?? null}
          framed={false}
        />
      </span>
    );
  }
  return (
    <SealedProductStill
      className={s.packArt}
      setCode={item.setCode ?? "MTG"}
      setName={item.setName}
      title={item.product}
      productLine={productLine}
      modelKind={modelKind}
      artUrl={item.keyArtUrl ?? null}
      eager={eager}
    />
  );
}

/** A listed item's picture: the printed card face (with real foil/3D treatment), or the 3D sealed product. */
export function ListingArt({
  item,
  interactiveFoil = false,
  hideFinishTag = false,
  eager = false,
}: {
  item: ListingItem;
  interactiveFoil?: boolean;
  hideFinishTag?: boolean;
  eager?: boolean;
}): ReactElement {
  return item.kind === "card" ? (
    <CardFace
      url={item.faceUrl}
      backUrl={item.backUrl ?? null}
      name={item.name}
      finish={item.finish}
      setCode={item.setCode}
      layout={item.layout}
      collectorNumber={item.number}
      promoTypes={item.promoTypes ?? null}
      borderColor={item.borderColor ?? null}
      squareCorners={item.squareCorners === true}
      serialNumber={item.serialNumber ?? null}
      neonColor={item.neonColor}
      patternKind={item.patternKind}
      interactiveFoil={interactiveFoil}
      hideFinishTag={hideFinishTag}
      loading={eager ? "eager" : "lazy"}
    />
  ) : (
    <PackListingArt
      item={item}
      interactiveFoil={interactiveFoil}
      eager={eager}
    />
  );
}

function showcaseBackdropUrl(item: ListingItem | null): string | null {
  if (!item) return null;
  if (item.kind === "card") return toArtCropUrl(item.artUrl ?? item.faceUrl);
  return item.keyArtUrl ?? null;
}

/**
 * Darker left showcase chamber shared by all Two-Tone Split Stage modals.
 * Renders the selected item's blurred artwork backdrop behind an interactive
 * 3D card/pack tilt, falling back to the deep obsidian chamber when empty.
 */
export function SplitShowcase({
  item,
  caption,
  fallbackArtUrl = null,
}: {
  item: ListingItem | null;
  caption?: string;
  /** Set artwork for a product that carries none of its own. */
  fallbackArtUrl?: string | null;
}): ReactElement {
  const blurred = useContentWarningBlurred(
    item?.kind === "card" ? item.name : "",
  );
  const backdropUrl = blurred
    ? null
    : (showcaseBackdropUrl(item) ?? fallbackArtUrl);

  return (
    <div className={s.splitShowcase}>
      <SplitStageBackdrop artUrl={backdropUrl} />
      <span className={s.splitShowcaseGlow} aria-hidden="true" />
      <div className={s.splitShowcaseArt}>
        {item ? <ListingArt item={item} interactiveFoil hideFinishTag /> : null}
      </div>
      {caption && <p className={s.splitShowcaseCaption}>{caption}</p>}
    </div>
  );
}

/**
 * The chosen item in every Market inspector, beside the gallery and in the
 * sheet alike: it stands in a dark chamber over its own artwork, named at the
 * foot, with what it costs and what can be done on the lighter pane below.
 */
export function MarketInspector({
  artUrl,
  art,
  title,
  longTitle = false,
  meta,
  children,
}: {
  /** Artwork softly blurred behind the item, or null for the plain chamber. */
  artUrl: string | null;
  art: ReactNode;
  title: string;
  /** Sets a question or a long product name a step smaller. */
  longTitle?: boolean;
  meta: ReactNode;
  children: ReactNode;
}): ReactElement {
  return (
    <div className={s.inspectorBody}>
      <SplitStageBackdrop artUrl={artUrl} />
      <span className={s.inspectorGlow} aria-hidden="true" />
      <div className={s.inspectorChamber}>
        <div className={s.inspectorArt}>{art}</div>
        <div className={s.inspectorHeader}>
          <h3
            className={s.inspectorTitle}
            data-long={longTitle ? "true" : undefined}
          >
            {title}
          </h3>
          <div className={s.inspectorMeta}>{meta}</div>
        </div>
      </div>
      <div className={s.inspectorControls}>{children}</div>
    </div>
  );
}

/** The set a printing or product belongs to, and how the printing is treated. */
export function ItemPrintingMeta({
  item,
}: {
  item: ListingItem;
}): ReactElement {
  const treatment =
    item.kind === "card" ? formatDisplayTreatment(item.finish) : null;
  return (
    <>
      <SetBadge
        setCode={item.setCode}
        setName={item.setName}
        variant="full"
        size="sm"
      />
      {treatment && <span>{`· ${treatment}`}</span>}
    </>
  );
}

/** The left chamber of a decision about one item, named at its foot. */
function ItemChamber({ item }: { item: ListingItem }): ReactElement {
  const packShowcase = useSetShowcaseArt(
    item.kind === "pack" ? (item.setCode ?? null) : null,
    item.kind === "pack",
  );
  const name = displayListingName(item);
  return (
    <div className={s.splitPane}>
      <SplitShowcase item={item} fallbackArtUrl={packShowcase.artUrl} />
      <div className={s.splitIdentity}>
        <div className={s.splitIdentityTitle} title={name}>
          {name}
        </div>
        <div className={s.inspectorMeta}>
          <ItemPrintingMeta item={item} />
        </div>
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
  useToastFeedback(
    text
      ? [
          {
            id: `listing-stage-${operation?.kind ?? "blocked"}`,
            tone: "error",
            text,
          },
        ]
      : [],
  );
  return null;
}

/** Sell now: what the best open bid pays for your copies, after the fee. */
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

  useEffect(() => {
    if (!open) return;
    setQty(1);
    setPending(false);
  }, [open, shown?.id]);

  if (!shown) return null;
  const activeQty = Math.max(1, Math.min(shown.quantity, qty));
  const gross = activeQty * shown.unitPriceCoins;
  const fee = marketplaceFeeCoins(activeQty, gross);
  const netPayout = gross - fee;
  const submit = async () => {
    setPending(true);
    try {
      const res = await onSell(shown, activeQty);
      if (res.ok) {
        onClose();
      } else {
        toast.error(
          formatCoinText(
            friendlyErrorMessage(res.message, "Couldn’t complete sale."),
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
      title={`Sell ${listingName(shown.item)}`}
      chrome="bare"
      className={s.splitDialog}
      busy={pending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!pending) onClose();
      }}
    >
      <div className={s.splitStageGrid}>
        <ItemChamber item={shown.item} />
        <div className={s.splitControls}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>Sell now</h3>
            <p className={s.splitSubtitle}>
              {`${formatQuantity(shown.item.kind, shown.quantity)} requested`}
            </p>
          </div>

          <div className={s.splitFields}>
            {shown.quantity > 1 && (
              <QuantityStepper
                ariaLabel="Sell quantity"
                decreaseLabel="Decrease sell quantity"
                increaseLabel="Increase sell quantity"
                size="lg"
                value={activeQty}
                min={1}
                max={shown.quantity}
                showMax
                disabled={pending}
                onChange={setQty}
              />
            )}

            <div className={s.splitLedger}>
              <div className={s.splitLedgerRow}>
                <span>Offer</span>
                <span className={s.splitLedgerVal}>
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  {gross.toLocaleString("en-US")}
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
                  <img className={s.inlineCoin} src={COIN} alt="" />
                  {netPayout.toLocaleString("en-US")}
                </span>
              </div>
            </div>
          </div>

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
  const unitPrice =
    shown.total !== null &&
    shown.quantity > 0 &&
    shown.total % shown.quantity === 0
      ? shown.total / shown.quantity
      : null;
  const isHeld = isPending || isUnconfirmed;

  return (
    <Dialog
      open={open}
      title="Cancel listing"
      chrome="bare"
      className={s.splitDialog}
      busy={isHeld}
      dismissOnBackdrop={false}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!isHeld) onClose();
      }}
    >
      <div className={s.splitStageGrid}>
        <ItemChamber item={shown.item} />
        <div className={s.splitControls}>
          <div className={s.splitHeader}>
            <h3 className={s.splitTitle}>Cancel listing</h3>
            <p className={s.splitSubtitle}>
              Your items return to your collection.
            </p>
          </div>

          <div className={s.splitFields}>
            <div className={s.splitLedger}>
              <div className={s.splitLedgerRow}>
                <span>Listed</span>
                <span className={s.splitLedgerVal}>
                  {formatQuantity(shown.item.kind, shown.quantity)}
                </span>
              </div>
              {unitPrice !== null && shown.quantity > 1 && (
                <div className={s.splitLedgerRow}>
                  <span>Price each</span>
                  <span className={s.splitLedgerVal}>
                    <img className={s.inlineCoin} src={COIN} alt="" />
                    {unitPrice.toLocaleString("en-US")}
                  </span>
                </div>
              )}
              <div className={s.splitLedgerDivider} aria-hidden="true" />
              <div className={s.splitTotalRow}>
                <span>Asking price</span>
                <CoinAmount amount={shown.total} iconSrc={COIN} />
              </div>
            </div>
          </div>

          <div className={s.splitFooter}>
            <button
              type="button"
              className={isUnconfirmed ? s.splitPrimaryBtn : s.splitDangerBtn}
              disabled={
                isPending || (!isUnconfirmed && stage?.kind === "rejected")
              }
              onClick={isUnconfirmed ? onCheck : onCancelListing}
            >
              {isPending ? (
                <LoaderCircle
                  className={s.buttonSpinner}
                  aria-label={isUnconfirmed ? "Checking" : "Cancelling"}
                />
              ) : isUnconfirmed ? (
                "Check status"
              ) : (
                "Cancel listing"
              )}
            </button>
            <button
              type="button"
              className={s.splitCancelLink}
              disabled={isHeld}
              onClick={onClose}
            >
              Keep listing
            </button>
          </div>
        </div>
      </div>
      <StageLine
        operation={operation?.kind === "cancel" ? operation : null}
        unconfirmed="Cancellation not confirmed."
        blocked={null}
      />
    </Dialog>
  );
}
