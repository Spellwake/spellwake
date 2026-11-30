import {
  useEffect,
  useMemo,
  useState,
  type ReactElement,
  type RefObject,
} from "react";
import { ChevronLeft } from "lucide-react";
import {
  ActionButton,
  Dialog,
  EmptyState,
  QuantityControl,
  TextField,
} from "@spellwake/ui";
import {
  listingName,
  readWhole,
  type ListingItem,
} from "../../market/listing-sources";
import { COIN, ListingArt } from "./ListingDialogs";
import * as s from "./market.css";

export type BuyOrderTarget = {
  assetId: string;
  item: ListingItem;
  referenceUnitPrice: number | null;
};

/**
 * Coin-escrowed Marketplace Buy Order dialog (Macro v5):
 * Available from Day 1 (Buy-Only mode), 0% buyer fee, escrows exact coins
 * (`quantity * unitPriceCoins`) until filled or cancelled.
 */
export function BuyOrderDialog({
  open,
  targets,
  balance,
  onPlace,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  targets: readonly BuyOrderTarget[];
  balance: number | null;
  onPlace: (input: {
    assetId: string;
    quantity: number;
    unitPriceCoins: number;
  }) => Promise<{ ok: true; orderId: string } | { ok: false; message: string }>;
  onClose: () => void;
  returnFocusRef: RefObject<HTMLElement | null>;
}): ReactElement {
  const [stage, setStage] = useState<"pick" | "terms">("pick");
  const [query, setQuery] = useState("");
  const [chosenId, setChosenId] = useState<string | null>(null);
  const [quantity, setQuantity] = useState("1");
  const [unitPrice, setUnitPrice] = useState("");
  const [touched, setTouched] = useState(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setStage("pick");
    setQuery("");
    setChosenId(null);
    setQuantity("1");
    setUnitPrice("");
    setTouched(false);
    setPending(false);
    setError(null);
  }, [open]);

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
  const chosen = targets.find((t) => t.assetId === chosenId) ?? null;

  const qty = readWhole(quantity);
  const unit = readWhole(unitPrice);
  const qtyError =
    qty === "invalid" || qty === null || qty < 1
      ? "Enter a whole number above 0."
      : null;
  const unitError =
    unit === "invalid" || unit === null || unit < 1
      ? "Enter a unit price of at least 1 coin."
      : null;
  const escrowTotal =
    typeof qty === "number" &&
    qty >= 1 &&
    typeof unit === "number" &&
    unit >= 1
      ? qty * unit
      : null;
  const balanceError =
    escrowTotal !== null && balance !== null && escrowTotal > balance
      ? `Requires ${escrowTotal.toLocaleString("en-US")} coins (you have ${balance.toLocaleString("en-US")}).`
      : null;

  const submit = async () => {
    if (!chosen || qtyError || unitError || balanceError || !escrowTotal) {
      setTouched(true);
      return;
    }
    setPending(true);
    setError(null);
    try {
      const result = await onPlace({
        assetId: chosen.assetId,
        quantity: qty as number,
        unitPriceCoins: unit as number,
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

  return (
    <Dialog
      open={open}
      title="Place buy order"
      size="standard"
      className={s.createDialog}
      busy={pending}
      returnFocusRef={returnFocusRef}
      onClose={() => {
        if (!pending) onClose();
      }}
      actions={
        stage === "pick" ? (
          <ActionButton
            treatment="compact-form"
            disabled={!chosen}
            onClick={() => {
              if (!chosen) return;
              if (chosen.referenceUnitPrice && unitPrice === "") {
                setUnitPrice(String(chosen.referenceUnitPrice));
              }
              setStage("terms");
            }}
          >
            Next
          </ActionButton>
        ) : (
          <ActionButton
            treatment="compact-form"
            emphasis="primary"
            pending={pending}
            disabled={
              pending ||
              !!qtyError ||
              (touched && (!!unitError || !!balanceError))
            }
            onClick={() => void submit()}
          >
            Escrow & place order
          </ActionButton>
        )
      }
    >
      {stage === "pick" ? (
        <div className={s.pickerBody}>
          <TextField
            type="search"
            label="Search cards and packs"
            placeholder="Search cards or packs…"
            hideLabel
            treatment="compact-form"
            value={query}
            onValueChange={setQuery}
          />
          <div className={s.pickerList}>
            {shown.length > 0 ? (
              <div
                className={s.orderList}
                role="listbox"
                aria-label="Available market assets"
              >
                {shown.map((target) => {
                  const selected = chosenId === target.assetId;
                  return (
                    <button
                      key={target.assetId}
                      type="button"
                      role="option"
                      aria-selected={selected}
                      className={s.orderRow}
                      onClick={() => setChosenId(target.assetId)}
                    >
                      <span className={s.orderRowArt} aria-hidden="true">
                        <ListingArt item={target.item} />
                      </span>
                      <span className={s.orderRowCopy}>
                        <span className={s.orderRowName}>
                          {listingName(target.item)}
                        </span>
                        <span className={s.orderRowMeta}>
                          {target.item.kind === "card"
                            ? `${target.item.setCode ?? target.item.setName} · ${target.item.finish}`
                            : target.item.setName}
                        </span>
                      </span>
                      <span className={s.orderRowPrice}>
                        {target.referenceUnitPrice !== null
                          ? `Ask from ${target.referenceUnitPrice.toLocaleString("en-US")} coins`
                          : "No active asks"}
                      </span>
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className={s.pickerQuiet}>
                <EmptyState
                  treatment="contained"
                  title="No matching cards or packs"
                />
              </div>
            )}
          </div>
        </div>
      ) : chosen ? (
        <div className={s.terms}>
          <button
            type="button"
            className={s.backLink}
            disabled={pending}
            onClick={() => setStage("pick")}
          >
            <ChevronLeft aria-hidden="true" />
            Back
          </button>
          <div className={s.termsItem}>
            <span className={s.termsArt} aria-hidden="true">
              <ListingArt item={chosen.item} />
            </span>
            <div className={s.termsCopy}>
              <h3 className={s.termsName}>{listingName(chosen.item)}</h3>
              {chosen.item.kind === "card" && (
                <p>
                  {chosen.item.setCode ?? chosen.item.setName} ·{" "}
                  {chosen.item.finish}
                </p>
              )}
              {balance !== null && (
                <p>Available balance: {balance.toLocaleString("en-US")} coins</p>
              )}
            </div>
          </div>
          <div className={s.field}>
            <span className={s.fieldLabel}>Quantity</span>
            <div className={s.fieldControl}>
              <QuantityControl
                label="Quantity"
                value={typeof qty === "number" ? qty : 0}
                treatment="joined"
                disabled={pending}
                canDecrease={typeof qty === "number" && qty > 1}
                canIncrease
                onDecrease={() =>
                  setQuantity(String(Math.max(1, (typeof qty === "number" ? qty : 1) - 1)))
                }
                onIncrease={() =>
                  setQuantity(String((typeof qty === "number" ? qty : 0) + 1))
                }
                edit={{
                  draft: quantity,
                  onChange: setQuantity,
                  ...(qtyError ? { error: qtyError } : {}),
                }}
              />
              {qtyError && (
                <p className={s.fieldError} role="alert">
                  {qtyError}
                </p>
              )}
            </div>
          </div>
          <div className={s.field}>
            <span className={s.fieldLabel}>Coins per unit</span>
            <div className={s.fieldControl}>
              <span className={s.priceField}>
                <img className={s.priceCoin} src={COIN} alt="" />
                <TextField
                  label="Coins per unit"
                  hideLabel
                  inputMode="numeric"
                  treatment="compact-form"
                  value={unitPrice}
                  disabled={pending}
                  onValueChange={setUnitPrice}
                  onBlur={() => setTouched(true)}
                  {...(touched && (unitError ?? balanceError)
                    ? { error: (unitError ?? balanceError)! }
                    : {})}
                />
              </span>
            </div>
          </div>
          <div className={s.feeSummary}>
            <div>
              <strong>Escrowed coins:</strong>{" "}
              {escrowTotal !== null
                ? `${escrowTotal.toLocaleString("en-US")} coins`
                : "Enter quantity and unit price"}
            </div>
            <div className={s.feeMuted}>
              Buy orders are open from Day 1 with 0% buyer fee. Escrowed coins
              are refunded in full if you cancel before fulfillment.
            </div>
          </div>
          {error && (
            <p className={s.stageLine} data-tone="known" role="alert">
              {error}
            </p>
          )}
        </div>
      ) : null}
    </Dialog>
  );
}
