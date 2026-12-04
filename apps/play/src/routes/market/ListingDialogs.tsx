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
  Dialog,
  SplitStageBackdrop,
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
import {
  SealedProduct3D,
  type SealedProductLine,
} from "@spellwake/sealed-products";
import { SetBadge } from "../../components/SetBadge";
import { toArtCropUrl } from "../../data/scryfall-images";
import { CardFace } from "../cards/CardFace";
import { useSetShowcaseArt, useSetSymbol } from "../packs/pack-assets";
import {
  buildSealedProductSkin,
  SealedProductStill,
} from "../packs/SealedProductStill";
import * as s from "./market.css";

export const COIN = `${import.meta.env.BASE_URL}coin.svg`;

export const isSpecialFinish = (finish: string): boolean => {
  const lower = finish.trim().toLowerCase();
  return lower.length > 0 && !lower.includes("nonfoil") && !lower.includes("non-foil");
};

export const formatQuantity = (kind: "card" | "pack", qty: number): string =>
  kind === "pack"
    ? `${qty} ${qty === 1 ? "pack" : "packs"}`
    : `${qty} ${qty === 1 ? "copy" : "copies"}`;

function inferBoosterProductLine(productName: string): SealedProductLine {
  const lower = productName.toLowerCase();
  if (lower.includes("collector")) return "collector_booster";
  if (lower.includes("draft")) return "draft_booster";
  if (lower.includes("set booster")) return "set_booster";
  if (lower.includes("jumpstart")) return "jumpstart_booster";
  if (lower.includes("promo")) return "promo_pack";
  return "play_booster";
}

function PackListingArt({
  item,
  interactiveFoil,
}: {
  item: Extract<ListingItem, { kind: "pack" }>;
  interactiveFoil: boolean;
}): ReactElement {
  const symbol = useSetSymbol(item.setCode ?? null, item.setName);
  const showcase = useSetShowcaseArt(item.setCode ?? null, interactiveFoil);
  const productLine = inferBoosterProductLine(item.product);
  if (interactiveFoil) {
    return (
      <span className={s.packArt}>
        <SealedProduct3D
          kind="booster_pack"
          skin={buildSealedProductSkin({
            setCode: item.setCode ?? "MTG",
            setName: item.setName,
            title: item.product,
            productLine,
            symbolUrl: symbol.url,
            artUrl: item.keyArtUrl ?? showcase.artUrl,
            secondaryArtUrl: showcase.secondaryArtUrl,
            commanderCardUrl: showcase.commanderCardUrl,
            dropCardUrls: showcase.dropCardUrls,
          })}
          size={240}
          interactive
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
      modelKind="booster_pack"
      artUrl={item.keyArtUrl ?? null}
    />
  );
}

/** A listed item's picture: the printed card face (with real foil/3D treatment), or the 3D sealed product. */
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
      promoTypes={item.promoTypes ?? null}
      interactiveFoil={interactiveFoil}
      hideFinishTag={hideFinishTag}
    />
  ) : (
    <PackListingArt item={item} interactiveFoil={interactiveFoil} />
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
  const special = item !== null && item.kind === "card" && isSpecialFinish(item.finish);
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
  meta: ReactNode;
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
  const meta = (
    <>
      <SetBadge
        setCode={shown.item.setCode}
        setName={shown.item.setName}
        variant="full"
        size="sm"
      />
      <span>{` · ${shown.quantity} requested`}</span>
    </>
  );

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
