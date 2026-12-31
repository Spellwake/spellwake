import { displayListingName } from "../../market/listing-sources";
import { SetBadge } from "../../components/SetBadge";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { COIN, ListingArt } from "./ListingDialogs";
import { formatDisplayTreatment, type BuyOrderTarget } from "./order-draft";
import * as s from "./market.css";

export function BidProductRow({
  target,
  selected,
  compactArt = false,
  onSelect,
  onConfirm,
}: {
  target: BuyOrderTarget;
  selected: boolean;
  compactArt?: boolean;
  onSelect: () => void;
  onConfirm: () => void;
}) {
  const treatment =
    target.item.kind === "card"
      ? formatDisplayTreatment(target.item.finish)
      : null;
  const thumbSrc = compactArt
    ? (target.thumbUrl ??
      (target.item.kind === "card" ? target.item.faceUrl : null))
    : null;
  const thumbBlurred = useContentWarningBlurred(
    target.item.kind === "card" ? target.item.name : "",
  );
  return (
    <button
      type="button"
      role="option"
      aria-selected={selected}
      className={s.modalPickerRow}
      onClick={onSelect}
      onDoubleClick={onConfirm}
    >
      <span className={s.modalPickerThumb} aria-hidden="true">
        {target.item.kind === "card" && thumbSrc ? (
          <img
            className={s.pickerThumbImg}
            style={
              thumbBlurred
                ? { filter: "blur(10px)", transform: "scale(1.08)" }
                : undefined
            }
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
            {displayListingName(target.item)}
          </span>
        </span>
        <span className={s.myMarketRowMeta}>
          <SetBadge
            setCode={target.item.setCode}
            setName={target.item.setName}
            variant="full"
            size="sm"
          />
          {treatment && <span>{` · ${treatment}`}</span>}
        </span>
      </span>
      <span className={s.modalPickerEnd}>
        {target.referenceUnitPrice !== null ? (
          <>
            <img className={s.inlineCoin} src={COIN} alt="" />
            {target.referenceUnitPrice.toLocaleString("en-US")}
          </>
        ) : (
          "—"
        )}
      </span>
    </button>
  );
}
