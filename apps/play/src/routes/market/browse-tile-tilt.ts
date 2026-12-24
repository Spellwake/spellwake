import type { PointerEvent, RefObject } from "react";
import { isFoilFinish } from "../../cosmetics/card-foils";
import { cardTilt } from "../cards/card-tilt";

export type HoverFoilCardInput = {
  finish?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  serialNumber?: string | null | undefined;
};

/**
 * Matches `CardFace`'s hover foil trigger (`!interactiveFoil && isFoil`): when
 * true, `CardFace` mounts its own live WebGL2 `FoilCardCanvas` bound to the
 * enclosing tile container, so the host tile must NOT apply a second CSS tilt.
 */
export function cardHasHoverFoilStage(card: HoverFoilCardInput): boolean {
  return isFoilFinish(card.finish, card.promoTypes, card.serialNumber);
}

/**
 * Single tilt authority for browse grid tiles across commerce, trading, custom
 * cards, and cosmetics: returns false whenever a foil card owns WebGL2 tilt or
 * the tile is disabled/lifted.
 */
export function shouldApplyTileCssTilt(options: {
  isFoilCard?: boolean | undefined;
  disabled?: boolean | undefined;
}): boolean {
  return !options.isFoilCard && !options.disabled;
}

export type UnifiedTileTiltHandlers =
  | {
      onPointerMove: (event: PointerEvent<HTMLElement>) => void;
      onPointerLeave: () => void;
      onPointerCancel: () => void;
    }
  | Record<string, never>;

/**
 * Unified single-source browse-tile tilt backed by `cardTilt`. Guarantees
 * zero double-rotation on interactive foil cards while preserving smooth
 * physical tilt for nonfoil cards and static sealed stills.
 */
export function unifiedTileTilt(
  ref: RefObject<HTMLElement | null>,
  options: {
    scale?: number | undefined;
    isFoilCard?: boolean | undefined;
    disabled?: boolean | undefined;
  } = {},
): UnifiedTileTiltHandlers {
  if (!shouldApplyTileCssTilt(options)) {
    return {};
  }
  return cardTilt(ref, options.scale ?? 1.03);
}

export function clearElementTilt(el: HTMLElement | null): void {
  if (!el) return;
  el.style.transform = "";
  el.style.transition = "";
}
