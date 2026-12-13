import {
  useEffect,
  useRef,
  useState,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
  type RefObject,
} from "react";
import {
  ConfirmationDialog,
  QuantityStepper,
  SplitStageBackdrop,
  SplitStageDialog,
  toast,
  type ListingItem as SummaryItem,
} from "@spellwake/ui";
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
import { useSetShowcaseArt } from "../packs/pack-assets";
import { SealedProductStill } from "../packs/SealedProductStill";
import * as s from "./market.css";

import { COIN_ICON_SRC } from "../../lib/coin-asset";

export const COIN = COIN_ICON_SRC;

export const formatDisplayTreatment = (finish: string): string | null => {
  const parts = finish
    .split("·")
    .map((part) => part.trim())
    .filter((part) => {
      const lower = part.toLowerCase();
      return lower.length > 0 && lower !== "nonfoil" && lower !== "non-foil";
    });
  return parts.length > 0 ? parts.join(" · ") : null;
};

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
      name={item.name}
      finish={item.finish}
      setCode={item.setCode}
      collectorNumber={item.number}
      promoTypes={item.promoTypes ?? null}
      interactiveFoil={interactiveFoil}
      hideFinishTag={hideFinishTag}
      loading={eager ? "eager" : "lazy"}
    />
  ) : (
    <PackListingArt item={item} interactiveFoil={interactiveFoil} eager={eager} />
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
}: {
  item: ListingItem | null;
  caption?: string;
}): ReactElement {
  const artRef = useRef<HTMLDivElement>(null);
  const backdropUrl = showcaseBackdropUrl(item);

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
      <SplitStageBackdrop artUrl={backdropUrl} />
      <span className={s.splitShowcaseGlow} aria-hidden="true" />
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
        finish: formatDisplayTreatment(item.finish) ?? "",
      }
    : { ...base, kind: "pack" };
}

function ModalItemPreview({
  item,
  meta,
}: {
  item: ListingItem;
  meta: ReactNode;
}): ReactElement {
  const treatment =
    item.kind === "card" ? formatDisplayTreatment(item.finish) : null;
  return (
    <div className={s.modalItem}>
      <div className={s.modalThumb} aria-hidden="true">
        <ListingArt item={item} hideFinishTag />
      </div>
      <div className={s.modalItemBody}>
        <div className={s.modalItemTitleRow}>
          <h3 className={s.modalItemName}>{displayListingName(item)}</h3>
        </div>
        <p className={s.modalItemMeta}>
          {meta}
          {treatment ? ` · ${treatment}` : null}
        </p>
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

  useEffect(() => {
    if (!open) return;
    setQty(1);
    setPending(false);
  }, [open, shown?.id]);

  const packShowcase = useSetShowcaseArt(
    shown?.item.kind === "pack" ? (shown.item.setCode ?? null) : null,
    Boolean(shown && shown.item.kind === "pack"),
  );

  if (!shown) return null;
  const activeQty = Math.max(1, Math.min(shown.quantity, qty));
  const gross = activeQty * shown.unitPriceCoins;
  const fee = marketplaceFeeCoins(activeQty, gross);
  const netPayout = gross - fee;
  const treatment =
    shown.item.kind === "card"
      ? formatDisplayTreatment(shown.item.finish)
      : null;
  const backdropUrl =
    shown.item.kind === "card"
      ? (toArtCropUrl(shown.item.faceUrl) ?? shown.item.faceUrl ?? null)
      : (shown.item.keyArtUrl ?? packShowcase.artUrl);
  const meta = (
    <>
      <SetBadge
        setCode={shown.item.setCode}
        setName={shown.item.setName}
        variant="full"
        size="sm"
      />
      {treatment && <span>{` · ${treatment}`}</span>}
      <span>{` · ${shown.quantity} requested`}</span>
    </>
  );

  const submit = async () => {
    setPending(true);
    try {
      const res = await onSell(shown, activeQty);
      if (res.ok) {
        onClose();
      } else {
        toast.error(friendlyErrorMessage(res.message, "Couldn’t complete sale."));
      }
    } finally {
      setPending(false);
    }
  };

  return (
    <SplitStageDialog
      open={open}
      title={`Sell ${listingName(shown.item)}`}
      busy={pending}
      returnFocusRef={returnFocusRef}
      backdropArtUrl={backdropUrl}
      showcase={
        <div className={s.splitShowcaseArt}>
          <ListingArt item={shown.item} interactiveFoil hideFinishTag />
        </div>
      }
      onClose={() => {
        if (!pending) onClose();
      }}
    >
      <div className={s.splitHeader}>
        <h3 className={s.splitTitle}>{displayListingName(shown.item)}</h3>
        <p className={s.splitSubtitle}>{meta}</p>
      </div>

      {shown.quantity > 1 && (
        <QuantityStepper
          ariaLabel="Sell quantity"
          decreaseLabel="Decrease sell quantity"
          increaseLabel="Increase sell quantity"
          treatment="pill"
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
    </SplitStageDialog>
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
  const meta = (
    <>
      <SetBadge
        setCode={shown.item.setCode}
        setName={shown.item.setName}
        variant="full"
        size="sm"
      />
      <span>{` · ${formatQuantity(shown.item.kind, shown.quantity)}`}</span>
    </>
  );

  return (
    <ConfirmationDialog
      open={open}
      title="Cancel listing"
      wide
      tone={isUnconfirmed ? "gold" : "danger"}
      pending={isPending}
      locked={isUnconfirmed}
      confirmDisabled={!isUnconfirmed && stage?.kind === "rejected"}
      cancelLabel="Keep listing"
      confirmLabel={isUnconfirmed ? "Check status" : "Cancel listing"}
      returnFocusRef={returnFocusRef}
      onCancel={onClose}
      onConfirm={isUnconfirmed ? onCheck : onCancelListing}
    >
      <div className={s.modalBody}>
        <ModalItemPreview item={shown.item} meta={meta} />
        <p className={s.modalHint}>
          Your items will return to your collection and the listing will be
          removed.
        </p>
        <StageLine
          operation={operation?.kind === "cancel" ? operation : null}
          unconfirmed="Cancellation not confirmed."
          blocked={null}
        />
      </div>
    </ConfirmationDialog>
  );
}
