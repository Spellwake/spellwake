import type {
  SealedProductLine,
  SealedProductModelKind,
} from "@spellwake/sealed-products";
import type { InspectorCardPreview } from "../../components/builder";
import {
  formatPrintingTreatment,
  resolveBackFaceUrl,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import type {
  CardZoomCard,
  CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import type { EventCard } from "./event-types";

const VALID_BORDER_COLORS = new Set<CardBorderColor>([
  "black",
  "white",
  "borderless",
  "silver",
  "gold",
]);

export function normalizeCardBorderColor(
  value: string | null | undefined,
): CardBorderColor | null {
  const normalized = value?.trim().toLowerCase();
  if (!normalized) return null;
  return VALID_BORDER_COLORS.has(normalized as CardBorderColor)
    ? (normalized as CardBorderColor)
    : null;
}

export type EventCardMetadataInput = {
  name: string;
  backName?: string | null | undefined;
  faceUrl?: string | null | undefined;
  backUrl?: string | null | undefined;
  externalPrintingRef?: string | null | undefined;
  oracleText?: string | null | undefined;
  rulesText?: string | null | undefined;
  finish?: string | null | undefined;
  setCode?: string | null | undefined;
  collectorNumber?: string | null | undefined;
  layout?: string | null | undefined;
  typeLine?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  frameEffects?: readonly string[] | null | undefined;
  borderColor?: string | null | undefined;
  fullArt?: boolean | null | undefined;
  squareCorners?: boolean | undefined;
  serialNumber?: string | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
};

function isAlreadyFormattedTreatment(rawFinish: string): boolean {
  return (
    rawFinish.includes(" · ") ||
    /\boriginal frame\b/i.test(rawFinish)
  );
}

export function resolveEventCardFinish(
  card: Pick<
    EventCardMetadataInput,
    "finish" | "promoTypes" | "frameEffects" | "borderColor" | "fullArt"
  >,
): string | null {
  const rawFinish = card.finish?.trim() || null;
  if (rawFinish && isAlreadyFormattedTreatment(rawFinish)) {
    return rawFinish;
  }
  const hasTreatments = Boolean(
    (card.promoTypes && card.promoTypes.length > 0) ||
      (card.frameEffects && card.frameEffects.length > 0) ||
      card.fullArt ||
      (card.borderColor && card.borderColor.toLowerCase() === "borderless"),
  );
  if (!rawFinish && !hasTreatments) return null;
  return formatPrintingTreatment({
    finish: rawFinish ?? "nonfoil",
    promoTypes: card.promoTypes ?? null,
    frameEffects: card.frameEffects ?? null,
    borderColor: card.borderColor ?? null,
    fullArt: card.fullArt ?? null,
  });
}

export function resolveEventCardBackUrl(
  card: Pick<
    EventCardMetadataInput,
    "backUrl" | "externalPrintingRef" | "layout" | "faceUrl"
  >,
): string | null {
  return resolveBackFaceUrl({
    backImageRef: card.backUrl ?? null,
    externalPrintingRef: card.externalPrintingRef ?? null,
    layout: card.layout ?? null,
    imageUrl: card.faceUrl ?? null,
  });
}

/**
 * Printing-aware grouping key for Draft & Limited pools so distinct finishes or
 * printings of the same card name remain individually inspectable while
 * identical copies still stack together.
 */
export function eventCardPoolKey(
  card: Pick<
    EventCard,
    "name" | "faceUrl" | "finish" | "setCode" | "collectorNumber"
  > & { poolKey?: string },
): string {
  if (card.poolKey) return card.poolKey;
  const variantParts = [
    card.finish?.trim().toLowerCase() ?? "",
    card.setCode?.trim().toUpperCase() ?? "",
    card.collectorNumber?.trim() ?? "",
  ];
  if (variantParts.some(Boolean)) {
    return `${card.name}|${variantParts.join("|")}|${card.faceUrl ?? ""}`;
  }
  return card.name;
}

export type EventInspectorPreview = InspectorCardPreview & {
  backName?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
  serialNumber?: string | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
};

/**
 * Maps an event/draft/limited card into the complete `BuilderInspectorPane`
 * preview payload, preserving finish, foil treatments, DFC back face, set code,
 * collector number, border, and frame metadata.
 */
export function toEventInspectorPreview(
  card: EventCardMetadataInput,
): EventInspectorPreview {
  const finish = resolveEventCardFinish(card);
  const backUrl = resolveEventCardBackUrl(card);
  const borderColor = normalizeCardBorderColor(card.borderColor);
  const setCode = card.setCode?.trim().toUpperCase() || null;
  return {
    url: card.faceUrl ?? null,
    backUrl,
    name: card.name,
    ...(card.backName ? { backName: card.backName } : {}),
    finish: finish ?? "Nonfoil",
    setCode,
    layout: card.layout ?? null,
    typeLine: card.typeLine ?? null,
    collectorNumber: card.collectorNumber ?? null,
    promoTypes: card.promoTypes ?? null,
    ...(borderColor ? { borderColor } : {}),
    ...(card.squareCorners ? { squareCorners: true } : {}),
    ...(card.serialNumber ? { serialNumber: card.serialNumber } : {}),
    ...(card.neonColor ? { neonColor: card.neonColor } : {}),
    ...(card.patternKind ? { patternKind: card.patternKind } : {}),
    hideFinishTag: !finish,
  };
}

/**
 * Maps any event/draft/limited/prize card into the complete `CardZoomCard`
 * payload so fullscreen inspection preserves foil, DFC, layout, and border
 * fidelity identically across every menu surface.
 */
export function toEventCardZoomCard(card: EventCardMetadataInput): CardZoomCard {
  const finish = resolveEventCardFinish(card);
  const backUrl = resolveEventCardBackUrl(card);
  const borderColor = normalizeCardBorderColor(card.borderColor);
  const setCode = card.setCode?.trim().toUpperCase() || null;
  const rulesText = card.rulesText ?? (card.oracleText || null);
  return {
    url: card.faceUrl ?? null,
    backUrl,
    name: card.name,
    ...(card.backName ? { backName: card.backName } : {}),
    ...(rulesText ? { rulesText } : {}),
    finish,
    setCode,
    layout: card.layout ?? null,
    typeLine: card.typeLine ?? null,
    collectorNumber: card.collectorNumber ?? null,
    promoTypes: card.promoTypes ?? null,
    ...(card.neonColor ? { neonColor: card.neonColor } : {}),
    ...(card.patternKind ? { patternKind: card.patternKind } : {}),
    ...(card.serialNumber ? { serialNumber: card.serialNumber } : {}),
    borderColor,
    squareCorners: Boolean(card.squareCorners),
  };
}

/**
 * Returns the element's current viewport bounding rect when non-empty, or null
 * when detached/hidden so callers never fabricate synthetic center origins.
 */
export function resolveOriginRect(
  element: HTMLElement | null | undefined,
): DOMRect | null {
  if (!element || typeof element.getBoundingClientRect !== "function") {
    return null;
  }
  const rect = element.getBoundingClientRect();
  if (rect.width <= 0 && rect.height <= 0) return null;
  return rect;
}

/**
 * Locates the rendered card or row element for a `BuilderListPane` entry ID.
 */
export function findBuilderEntryOriginElement(
  container: HTMLElement | null | undefined,
  entryId: string | null | undefined,
): HTMLElement | null {
  if (!container || !entryId) return null;
  const escaped =
    typeof CSS !== "undefined" && typeof CSS.escape === "function"
      ? CSS.escape(entryId)
      : entryId.replace(/["\\]/g, "\\$&");
  return container.querySelector<HTMLElement>(`[data-entry-id="${escaped}"]`);
}

export interface SealedZoomProduct {
  setCode: string;
  setName: string;
  title: string;
  productLine: SealedProductLine;
  modelKind: SealedProductModelKind;
  artUrl?: string | null;
}

export type ActiveOriginZoom =
  | {
      kind: "card";
      card: CardZoomCard;
      sourceKey: string | null;
      sourceRect: DOMRect | null;
      origin: CardZoomOrigin | null;
      portalTarget: Element | null;
    }
  | {
      kind: "sealed";
      product: SealedZoomProduct;
      sourceKey: string | null;
      origin: CardZoomOrigin | null;
      portalTarget: Element | null;
    };

export interface OriginZoomState {
  active: ActiveOriginZoom | null;
  /**
   * True while the active zoom overlay is playing its return FLIP animation.
   * Keeping `active` (including `portalTarget`, `sourceRect`, `origin`, and
   * subject) stable until `exit_complete` prevents top-layer `<dialog>` portal
   * flips that would unmount `AnimatePresence` and strand `liftedEl` hidden.
   */
  closing: boolean;
  /** Identifier of the originating card/product currently hidden during zoom + return flight. */
  liftedKey: string | null;
  /** Originating DOM element currently hidden during zoom + return flight. */
  liftedEl: HTMLElement | null;
}

export const INITIAL_ORIGIN_ZOOM_STATE: OriginZoomState = {
  active: null,
  closing: false,
  liftedKey: null,
  liftedEl: null,
};

export type OriginZoomAction =
  | {
      type: "open_card";
      card: CardZoomCard;
      sourceEl: HTMLElement | null;
      sourceKey?: string | null;
      sourceRect: DOMRect | null;
      origin: CardZoomOrigin | null;
      portalTarget: Element | null;
    }
  | {
      type: "open_sealed";
      product: SealedZoomProduct;
      sourceEl: HTMLElement | null;
      sourceKey?: string | null;
      origin: CardZoomOrigin | null;
      portalTarget: Element | null;
    }
  | { type: "close" }
  | { type: "exit_complete" }
  | { type: "reset" };

/**
 * Pure state machine governing shared origin-tracked card & sealed zoom:
 * - Opening captures the originating element & hides it (`liftedEl`).
 * - Closing marks `closing: true` while keeping `active` (origin, rect, portalTarget)
 *   and `liftedEl` intact throughout the return FLIP flight.
 * - `exit_complete` clears `active` and restores the originating element at landing.
 * - `reset` clears active + lifted state deterministically on route/subject change.
 */
export function originZoomReducer(
  state: OriginZoomState,
  action: OriginZoomAction,
): OriginZoomState {
  switch (action.type) {
    case "open_card":
      return {
        active: {
          kind: "card",
          card: action.card,
          sourceKey: action.sourceKey ?? null,
          sourceRect: action.sourceRect,
          origin: action.origin,
          portalTarget: action.portalTarget,
        },
        closing: false,
        liftedKey: action.sourceKey ?? null,
        liftedEl: action.sourceEl,
      };
    case "open_sealed":
      return {
        active: {
          kind: "sealed",
          product: action.product,
          sourceKey: action.sourceKey ?? null,
          origin: action.origin,
          portalTarget: action.portalTarget,
        },
        closing: false,
        liftedKey: action.sourceKey ?? null,
        liftedEl: action.sourceEl,
      };
    case "close":
      if (!state.active || state.closing) return state;
      return {
        ...state,
        closing: true,
      };
    case "exit_complete":
      if (!state.closing && state.active !== null) return state;
      if (
        state.active === null &&
        !state.closing &&
        state.liftedKey === null &&
        state.liftedEl === null
      ) {
        return state;
      }
      return INITIAL_ORIGIN_ZOOM_STATE;
    case "reset":
      if (
        state.active === null &&
        !state.closing &&
        state.liftedKey === null &&
        state.liftedEl === null
      ) {
        return state;
      }
      return INITIAL_ORIGIN_ZOOM_STATE;
  }
}

/**
 * Deterministically hides an originating DOM element while lifted into zoom
 * inspection and returns a cleanup callback restoring its prior inline styles.
 */
export function applyZoomLiftedState(el: HTMLElement): () => void {
  const prevOpacity = el.style.opacity;
  const prevPointerEvents = el.style.pointerEvents;
  el.setAttribute("data-zoom-lifted", "true");
  el.style.opacity = "0";
  el.style.pointerEvents = "none";
  return () => {
    el.removeAttribute("data-zoom-lifted");
    el.style.opacity = prevOpacity;
    el.style.pointerEvents = prevPointerEvents;
  };
}
