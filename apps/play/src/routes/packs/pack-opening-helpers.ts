import type { SealedProductModelKind } from "@spellwake/sealed-products";
import type { PackCard } from "../../collection/pack-sources";
import {
  inspectionLayout,
  parseCardTreatment,
  zoomAutoRotation,
} from "../../cosmetics/card-foils";

export type PackCardStageInput = Pick<
  PackCard,
  "finish" | "promoTypes" | "serialNumber" | "borderColor" | "squareCorners"
>;

/**
 * Matches `CardFace`'s WebGL2 stage condition 1-to-1 so slot-level CSS tilt is
 * disabled whenever `CardFace` mounts a live WebGL2 tilt stage (foils,
 * promo-foils, serialized plaques, special printed borders, or square corners).
 */
export function cardUsesWebGLStage(card: PackCardStageInput): boolean {
  const treatment = parseCardTreatment(
    card.finish,
    card.promoTypes,
    card.serialNumber,
  );
  const isFoil = treatment.finish !== "nonfoil";
  const hasSerial = Boolean(treatment.serialNumber ?? card.serialNumber);
  const hasSpecialBorder =
    Boolean(card.borderColor) &&
    card.borderColor !== "black" &&
    card.borderColor !== "borderless";
  return isFoil || hasSerial || hasSpecialBorder || Boolean(card.squareCorners);
}

/**
 * Single tilt authority for pack opening slots: never apply CSS tilt when
 * reduced motion is requested, when the slot is currently lifted into
 * inspection, or when the revealed card owns a live WebGL2 foil stage.
 */
export function shouldApplyPackSlotTilt(options: {
  isUp: boolean;
  reduce: boolean;
  isLifted: boolean;
  card: PackCardStageInput;
}): boolean {
  if (options.reduce || options.isLifted) return false;
  if (options.isUp && cardUsesWebGLStage(options.card)) return false;
  return true;
}

export const PACK_CARD_SLOT_FRAME_SELECTOR = "[data-card-slot-frame]";
export const PACK_SEALED_SLOT_FRAME_SELECTOR = "[data-sealed-slot-frame]";

/**
 * Resolve the stationary outer slot element (`<li>`) for a pack card or sealed
 * grant so initial click inspection and keyboard stepping measure the exact
 * same untransformed bounding box.
 */
export function resolvePackSlotFrameElement(
  list: ParentNode | null,
  selector: string,
  index: number,
): Element | null {
  if (!list || index < 0) return null;
  return list.querySelectorAll(selector)[index] ?? null;
}

export function isSidewaysPackCard(
  card: Pick<PackCard, "layout" | "typeLine" | "name">,
): boolean {
  const normalizedLayout = inspectionLayout(card.layout, undefined, card.name);
  const rotation = zoomAutoRotation({
    layout: normalizedLayout,
    typeLine: card.typeLine,
  });
  return rotation === 90;
}

export function measurePackCardSlot(
  list: ParentNode | null,
  index: number,
  card: Pick<PackCard, "layout" | "typeLine" | "name">,
  fallbackRect?: DOMRect,
): {
  sourceRect: DOMRect;
  rotated: boolean;
} | null {
  const frameElement = resolvePackSlotFrameElement(
    list,
    PACK_CARD_SLOT_FRAME_SELECTOR,
    index,
  );
  const rect = frameElement?.getBoundingClientRect() ?? fallbackRect ?? null;
  if (!rect) return null;
  return {
    sourceRect: rect,
    rotated: isSidewaysPackCard(card),
  };
}

export function buildSealedGrantSquareRect(
  rect: DOMRect,
  modelKind: SealedProductModelKind,
): DOMRect {
  // Booster pack stills use `fillHeight` inside the 63:88 slot so their 1:1 canvas
  // spans `rect.height x rect.height`; other sealed boxes fit within `rect.width`.
  const visualSize = modelKind === "booster_pack" ? rect.height : rect.width;
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  return new DOMRect(
    cx - visualSize / 2,
    cy - visualSize / 2,
    visualSize,
    visualSize,
  );
}
