import {
  inspectionLayout,
  zoomAutoRotation,
} from "../../cosmetics/card-foils";
import type { ListingItem } from "../../market/listing-sources";
import type { OfferLine } from "../../trade/trade-sources";
import {
  cardHasHoverFoilStage,
  shouldApplyTileCssTilt,
} from "../market/browse-tile-tilt";

export type TradeOfferSide = "receive" | "give";

export function makeTradeOfferSlotKey(
  side: TradeOfferSide,
  lineId: string,
): string {
  return `${side}:${lineId}`;
}

export function isTradeSlotLifted(
  liftedSlotKey: string | null,
  side: TradeOfferSide,
  lineId: string,
): boolean {
  return (
    liftedSlotKey !== null &&
    liftedSlotKey === makeTradeOfferSlotKey(side, lineId)
  );
}

export function hasTradeOfferSlot(
  slotKey: string,
  receivedLines: readonly Pick<OfferLine, "id">[],
  givenLines: readonly Pick<OfferLine, "id">[],
): boolean {
  if (slotKey.startsWith("receive:")) {
    const lineId = slotKey.slice("receive:".length);
    return receivedLines.some((line) => line.id === lineId);
  }
  if (slotKey.startsWith("give:")) {
    const lineId = slotKey.slice("give:".length);
    return givenLines.some((line) => line.id === lineId);
  }
  return false;
}

export function isSidewaysTradeCard(
  item: Extract<ListingItem, { kind: "card" }>,
): boolean {
  const normalizedLayout = inspectionLayout(
    item.layout,
    item.rules,
    item.name,
  );
  const rotation = zoomAutoRotation({
    layout: normalizedLayout,
    typeLine: item.type,
  });
  return rotation === 90;
}

export function shouldApplyTradeOfferTilt(options: {
  item: ListingItem | null;
  isLifted: boolean;
}): boolean {
  const isFoilCard =
    options.item?.kind === "card" && cardHasHoverFoilStage(options.item);
  return shouldApplyTileCssTilt({
    isFoilCard,
    disabled: options.isLifted,
  });
}
