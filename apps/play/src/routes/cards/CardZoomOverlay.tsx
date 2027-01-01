import {
  useLayoutEffect,
  useEffect,
  useRef,
  useState,
  type ReactElement,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { RefreshCw, RotateCcw, RotateCw } from "@spellwake/ui/icons";
import type { CardWearTierId } from "@spellwake/booster-pack";
import {
  zoomRotationStep,
  splitFaceNames,
  zoomAutoRotation,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import { motionLanguage as m } from "../../lib/motion";
import { CardPreviewFace } from "./CardPreviewFace";
import { grip, tiltSurface } from "./card-interaction.css";
import {
  hidePromotedSourceElement,
  resolveCardFlipPreview,
} from "./card-preview-policy";
export { hidePromotedSourceElement };
import { cardTilt, resolveMenuCardCursor } from "./card-tilt";
import * as s from "./card-zoom-overlay.css";

/** The CSS angle 270° is a counterclockwise quarter turn. Reverse the arrow on reset. */
export function rotationControl(step: 90 | 180 | 270 | null, current: number) {
  const reset = current === step;
  const counterclockwise = reset ? step === 90 : step === 270;
  return {
    RotateIcon: counterclockwise ? RotateCcw : RotateCw,
    rotationLabel: reset ? "Upright" : `Rotate ${step === 270 ? 90 : step}°`,
  };
}

export type CardZoomOrigin = {
  /** Horizontal offset from viewport center to source element center (px). */
  dx: number;
  /** Vertical offset from viewport center to source element center (px). */
  dy: number;
  /** Ratio of source width to zoomed target width. */
  scale: number;
  /** Zoomed stage width in CSS pixels. */
  width: number;
};

export type CardZoomCard = {
  /** Front face URL (or active face URL when `backUrl` is not provided). */
  url: string | null;
  /** Back face URL for double-faced cards (Transform, MDFC, Battle, Reversible). */
  backUrl?: string | null | undefined;
  name: string;
  rulesText?: string | null | undefined;
  /** Optional explicit back face display name; derived from `"Front // Back"` when omitted. */
  backName?: string | null | undefined;
  finish?: string | null | undefined;
  setCode?: string | null | undefined;
  layout?: string | null | undefined;
  typeLine?: string | null | undefined;
  flipped?: boolean | undefined;
  collectorNumber?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
  serialNumber?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
  wearTier?: CardWearTierId | null | undefined;
  wearSeed?: number | undefined;
  contentWarning?: boolean | undefined;
  rotation?: 0 | 90 | 180 | 270 | undefined;
};

/** Resolve the effective zoom rotation for a card, auto-rotating sideways layouts to 90°. */
export function resolveZoomCardRotation(
  card: Pick<CardZoomCard, "rotation" | "layout" | "typeLine" | "flipped">,
): 0 | 90 | 180 | 270 {
  if (card.rotation !== undefined) return card.rotation;
  return zoomAutoRotation({
    layout: card.layout,
    typeLine: card.typeLine,
    flipped: card.flipped,
  });
}

function maxRotatedStageWidth(
  aspectRatio: number,
  maxWidth: number,
  verticalClearance: number,
): number {
  const visualMaxWidth = Math.min(680, window.innerWidth * 0.86);
  const visualMaxHeight = Math.max(1, window.innerHeight - verticalClearance);
  return Math.round(
    Math.min(maxWidth, visualMaxWidth * aspectRatio, visualMaxHeight),
  );
}

function maxPortraitStageWidth(
  aspectRatio: number,
  maxWidth: number,
  verticalClearance: number,
): number {
  return Math.round(
    Math.min(
      maxWidth,
      window.innerWidth * 0.84,
      Math.max(1, window.innerHeight - verticalClearance) * aspectRatio,
    ),
  );
}

function isEditableEventTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === "INPUT" ||
    tag === "TEXTAREA" ||
    tag === "SELECT" ||
    target.isContentEditable
  );
}

/**
 * Computes the FLIP transform delta from a source bounding rect to the
 * centered inspection stage so the subject lifts smoothly from its slot and
 * lands back in place when dismissed.
 */
export function computeZoomOrigin(
  rect: DOMRect,
  options?: {
    /** Width-to-height ratio of the zoomed subject (default 0.717 for MTG cards). */
    aspectRatio?: number;
    /** Maximum zoomed width in CSS pixels (default 440, or 480 when rotated 90°). */
    maxWidth?: number;
    /** Extra room below the tilted card for match controls. */
    verticalClearance?: number;
    /** True when the zoomed card is rotated 90°/270° into landscape orientation. */
    rotated?: boolean;
    /** True when the source element itself is already rotated 90°/270° in layout. */
    sourceRotated?: boolean;
  },
): CardZoomOrigin {
  const aspectRatio = options?.aspectRatio ?? 0.717;
  const maxWidth = options?.maxWidth ?? (options?.rotated ? 480 : 440);
  const clearance = options?.verticalClearance ?? 100;
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const vx = window.innerWidth / 2;
  const vy = window.innerHeight / 2;
  const targetWidth = options?.rotated
    ? maxRotatedStageWidth(aspectRatio, maxWidth, clearance)
    : maxPortraitStageWidth(aspectRatio, maxWidth, clearance);
  // When the source slot is already rotated 90°/270°, its bounding rect's height
  // corresponds to the card's unrotated CSS width.
  const sourceUnrotatedWidth = options?.sourceRotated ? rect.height : rect.width;
  return {
    dx: cx - vx,
    dy: cy - vy,
    scale: sourceUnrotatedWidth / Math.max(1, targetWidth),
    width: targetWidth,
  };
}

/** Card-proportioned alias for `computeZoomOrigin`. */
export function computeCardZoomOrigin(
  rect: DOMRect,
  options?: {
    rotated?: boolean;
    sourceRotated?: boolean;
    verticalClearance?: number;
  },
): CardZoomOrigin {
  return computeZoomOrigin(rect, {
    aspectRatio: 0.717,
    maxWidth: options?.rotated ? 480 : 440,
    ...(options?.rotated ? { rotated: true } : {}),
    ...(options?.sourceRotated ? { sourceRotated: true } : {}),
    ...(options?.verticalClearance !== undefined
      ? { verticalClearance: options.verticalClearance }
      : {}),
  });
}

/**
 * Shared full-viewport FLIP zoom overlay used by `PackOpening`,
 * `CardPreviewStage`, and `SealedPreviewStage`. Lifts any dynamic preview from
 * `origin` to the center of the viewport and zooms it back to `origin` when
 * clicking the backdrop or pressing Escape.
 *
 * Portals to `document.body` by default so side panels with `overflow: hidden`,
 * `transform`, or `backdrop-filter` never clip or trap `position: fixed`. Pass
 * `portal={false}` when already hosted inside a top-layer `<dialog>`.
 */
export function StageZoomOverlay({
  isOpen,
  ariaLabel,
  origin,
  onClose,
  onExitComplete,
  onArrive,
  onStep,
  portal = true,
  portalTarget,
  belowCard,
  initialRotateOffset = 0,
  centerOffset = 0,
  centerOffsetY = 0,
  sideways = false,
  children,
}: {
  isOpen: boolean;
  ariaLabel: string;
  origin: CardZoomOrigin | null;
  onClose: () => void;
  onExitComplete?: () => void;
  onArrive?: () => void;
  /** Optional Left/Right arrow navigation while zoomed (used by PackOpening). */
  onStep?: (delta: -1 | 1) => void;
  portal?: boolean;
  /** Optional custom portal container (e.g. an enclosing top-layer `<dialog>`). Defaults to `document.body`. */
  portalTarget?: Element | null | undefined;
  /** Additional controls in the same scrollable column as the face. */
  belowCard?: ReactNode;
  /** Starting/ending rotation delta (deg) so FLIP smoothly turns sideways cards on zoom. */
  initialRotateOffset?: number;
  centerOffset?: number;
  centerOffsetY?: number;
  /** Account for the visual height of a rotated face in the scrollable stage. */
  sideways?: boolean;
  children: ReactNode;
}): ReactElement | null {
  const reduce = !useAllowsControlMotion();

  useEffect(() => {
    if (!isOpen) return;
    const handleKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      }
      if (onStep && event.key === "ArrowLeft") {
        event.preventDefault();
        event.stopPropagation();
        onStep(-1);
        return;
      }
      if (onStep && event.key === "ArrowRight") {
        event.preventDefault();
        event.stopPropagation();
        onStep(1);
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  }, [isOpen, onClose, onStep]);

  const topLayerRef = useRef<HTMLDialogElement>(null);
  const [topLayerActive, setTopLayerActive] = useState(false);
  const useTopLayer = portal && Boolean(portalTarget);

  useEffect(() => {
    if (!useTopLayer) return;
    if (isOpen) {
      setTopLayerActive(true);
      return;
    }
    if (!topLayerActive) return;
    const timer = window.setTimeout(() => {
      if (topLayerRef.current?.open) {
        topLayerRef.current.close();
      }
      setTopLayerActive(false);
      onExitComplete?.();
    }, 320);
    return () => window.clearTimeout(timer);
  }, [useTopLayer, isOpen, topLayerActive, onExitComplete]);

  useEffect(() => {
    if (!useTopLayer || !topLayerActive) return;
    const dialog = topLayerRef.current;
    if (!dialog) return;
    if (!dialog.open && typeof dialog.showModal === "function") {
      dialog.showModal();
    }
    return () => {
      if (dialog.open) {
        dialog.close();
      }
    };
  }, [useTopLayer, topLayerActive]);

  const handleExitComplete = (): void => {
    if (useTopLayer) {
      if (topLayerRef.current?.open) {
        topLayerRef.current.close();
      }
      setTopLayerActive(false);
    }
    onExitComplete?.();
  };

  const stageWidth = origin?.width ?? 420;
  // Rotation changes the visible height, but leaves the portrait layout box in place.
  const stageMarginBlock = sideways
    ? -Math.round((stageWidth / 0.717 - stageWidth) / 2)
    : 0;
  const content = (
    <AnimatePresence onExitComplete={handleExitComplete}>
      {isOpen && (
        <motion.div
          className={s.overlay}
          data-stacked={belowCard ? "" : undefined}
          role={portal && !useTopLayer ? "dialog" : undefined}
          aria-modal={portal && !useTopLayer ? true : undefined}
          aria-label={ariaLabel}
          initial={reduce ? false : { backgroundColor: "rgba(4, 7, 12, 0)" }}
          animate={{ backgroundColor: "rgba(4, 7, 12, 0.84)" }}
          exit={
            reduce
              ? { opacity: 0, transition: { duration: 0 } }
              : { backgroundColor: "rgba(4, 7, 12, 0)" }
          }
          transition={{ duration: reduce ? 0 : 0.22, ease: m.ease.arrive }}
          onClick={onClose}
        >
          <motion.div
            className={s.cardStage}
            onAnimationComplete={() => onArrive?.()}
            style={{
              width: stageWidth,
              marginBlock: stageMarginBlock ? `${stageMarginBlock}px` : undefined,
            }}
            initial={
              reduce
                ? false
                : {
                    x: origin?.dx ?? 0,
                    y: origin?.dy ?? 0,
                    scale: origin?.scale ?? 0.5,
                    rotate: initialRotateOffset,
                  }
            }
            animate={{ x: centerOffset, y: centerOffsetY, scale: 1, rotate: 0 }}
            exit={
              reduce
                ? { opacity: 0, transition: { duration: 0 } }
                : {
                    x: origin?.dx ?? 0,
                    y: origin?.dy ?? 0,
                    scale: origin?.scale ?? 0.5,
                    rotate: initialRotateOffset,
                    transition: {
                      type: "spring",
                      stiffness: 440,
                      damping: 38,
                      mass: 0.85,
                    },
                  }
            }
            transition={
              reduce
                ? { duration: 0 }
                : {
                    type: "spring",
                    stiffness: 400,
                    damping: 34,
                    mass: 0.85,
                  }
            }
            onClick={(event) => event.stopPropagation()}
          >
            {children}
          </motion.div>
          {belowCard}
        </motion.div>
      )}
    </AnimatePresence>
  );

  if (portal && typeof document !== "undefined") {
    if (useTopLayer) {
      if (!topLayerActive && !isOpen) return null;
      return createPortal(
        <dialog
          ref={topLayerRef}
          aria-label={ariaLabel}
          onCancel={(event) => {
            event.preventDefault();
            onClose();
          }}
          style={{
            position: "fixed",
            inset: 0,
            width: "100vw",
            height: "100vh",
            maxWidth: "100vw",
            maxHeight: "100vh",
            margin: 0,
            padding: 0,
            border: "none",
            background: "transparent",
            overflow: "visible",
          }}
        >
          {content}
        </dialog>,
        document.body,
      );
    }
    return createPortal(content, document.body);
  }
  return content;
}

/**
 * Shared full-viewport card zoom overlay backed by `StageZoomOverlay`.
 *
 * Includes interactive Flip (`F`) and Rotate (`R`) controls whenever the zoomed
 * card has a back face or rotatable layout, smoothly re-orienting Battles and
 * other orientation-changing DFCs while flipping.
 *
 * When `sourceElement` is provided, automatically measures its live rect and
 * deterministically hides/restores it while lifted so no duplicate visible card
 * remains behind the inspected card.
 */
export function CardZoomOverlay({
  card: input,
  fallback,
  sourceRect,
  sourceElement,
  panel,
  hasDetails = false,
  hasActions = false,
  closing = false,
  onArrive,
  origin,
  sourceRotation = 0,
  onClose,
  onExitComplete,
  onStep,
  onFlippedChange,
  onRotationChange,
  portal = true,
  portalTarget,
}: {
  card: CardZoomCard | null;
  fallback?: ReactNode;
  sourceRect?: DOMRect | null | undefined;
  /** Optional originating DOM element to measure and deterministically hide/restore while lifted. */
  sourceElement?: HTMLElement | null | undefined;
  closing?: boolean;
  onArrive?: () => void;
  hasDetails?: boolean;
  hasActions?: boolean;
  panel?: (state: {
    width: number;
    top: number;
    stacked: boolean;
    tools: ReactNode;
  }) => ReactNode;
  origin: CardZoomOrigin | null;
  /** Rotation (deg) of the source slot before zooming so FLIP smoothly turns into place. */
  sourceRotation?: number;
  onClose: () => void;
  onExitComplete?: () => void;
  /** Optional Left/Right arrow navigation while zoomed (used by PackOpening). */
  onStep?: (delta: -1 | 1) => void;
  /** Optional sync callback invoked when the user flips the card while zoomed. */
  onFlippedChange?: ((next: boolean) => void) | undefined;
  /** Optional sync callback invoked when the user rotates the card while zoomed. */
  onRotationChange?: ((next: 0 | 90 | 180 | 270) => void) | undefined;
  portal?: boolean;
  portalTarget?: Element | null | undefined;
}): ReactElement | null {
  const flipResolution = input
    ? resolveCardFlipPreview({
        url: input.url,
        backUrl: input.backUrl,
        layout: input.layout,
        rulesText: input.rulesText,
        name: input.name,
      })
    : null;
  const card = input
    ? {
        ...input,
        layout: flipResolution?.layout,
      }
    : null;
  const cardIdentity = card
    ? `${card.url ?? ""}|${flipResolution?.backUrl ?? ""}|${card.name}`
    : null;
  const [zoomState, setZoomState] = useState<{
    identity: string | null;
    flipped: boolean;
    manualRotation: 0 | 90 | 180 | 270 | undefined;
  }>({
    identity: cardIdentity,
    flipped: Boolean(card?.flipped),
    manualRotation: card?.rotation,
  });
  const stateMatches = zoomState.identity === cardIdentity;
  if (!stateMatches) {
    setZoomState({
      identity: cardIdentity,
      flipped: Boolean(card?.flipped),
      manualRotation: card?.rotation,
    });
  }
  const zoomFlipped = stateMatches ? zoomState.flipped : Boolean(card?.flipped);
  const manualRotation = stateMatches ? zoomState.manualRotation : card?.rotation;

  const resolvedBackUrl = flipResolution?.backUrl ?? null;
  const hasBackFace = Boolean(flipResolution?.canFlip);
  const effectiveFlipped = hasBackFace && zoomFlipped;
  const rotationStep = card
    ? zoomRotationStep(card.layout, card.typeLine, effectiveFlipped)
    : null;
  const effectiveRotation: 0 | 90 | 180 | 270 = card
    ? resolveZoomCardRotation({
        rotation: manualRotation,
        layout: card.layout,
        typeLine: card.typeLine,
        flipped: effectiveFlipped,
      })
    : 0;
  const hasControls = hasBackFace || rotationStep !== null;
  const { RotateIcon, rotationLabel } = rotationControl(
    rotationStep,
    effectiveRotation,
  );

  // Track promoted sourceElement in pure React state (never mutating refs during
  // render) so the originating element stays hidden throughout open + exit flight
  // and restores deterministically on exit completion, source change, or unmount.
  const isOpen = card !== null && !closing;
  const [liftState, setLiftState] = useState<{
    wasOpen: boolean;
    activeElement: HTMLElement | null;
    retainedElement: HTMLElement | null;
    retainedRect: DOMRect | null;
  }>(() => ({
    wasOpen: isOpen,
    activeElement: isOpen ? (sourceElement ?? null) : null,
    retainedElement: null,
    retainedRect: null,
  }));
  const currentSourceEl = sourceElement ?? null;
  if (isOpen) {
    if (
      !liftState.wasOpen ||
      liftState.activeElement !== currentSourceEl ||
      liftState.retainedElement !== null
    ) {
      setLiftState({
        wasOpen: true,
        activeElement: currentSourceEl,
        retainedElement: null,
        retainedRect: null,
      });
    }
  } else if (liftState.wasOpen) {
    const closingEl = currentSourceEl ?? liftState.activeElement;
    const closingRect =
      sourceRect ??
      (closingEl && closingEl.isConnected
        ? closingEl.getBoundingClientRect()
        : null);
    setLiftState({
      wasOpen: false,
      activeElement: null,
      retainedElement: closingEl,
      retainedRect:
        closingRect && closingRect.width > 0 && closingRect.height > 0
          ? closingRect
          : liftState.retainedRect,
    });
  }

  const liftedElement = isOpen
    ? currentSourceEl
    : liftState.retainedElement;
  useLayoutEffect(() => {
    if (!liftedElement) return;
    return hidePromotedSourceElement(liftedElement);
  }, [liftedElement]);

  const toggleFlip = (): void => {
    if (!card || !hasBackFace) return;
    const nextFlipped = !effectiveFlipped;
    setZoomState({
      identity: cardIdentity,
      flipped: nextFlipped,
      manualRotation: undefined,
    });
    // Clear manual rotation when the target face changes orientation (e.g. a
    // landscape Battle front flipping to its portrait Creature/Enchantment back).
    const nextAuto = zoomAutoRotation({
      layout: card.layout,
      typeLine: card.typeLine,
      flipped: nextFlipped,
    });
    onFlippedChange?.(nextFlipped);
    if (onRotationChange && nextAuto === 0) {
      onRotationChange(0);
    }
  };

  const toggleRotate = (): void => {
    if (!card || rotationStep === null) return;
    const nextRotation: 0 | 90 | 180 | 270 =
      effectiveRotation === rotationStep ? 0 : rotationStep;
    setZoomState({
      identity: cardIdentity,
      flipped: effectiveFlipped,
      manualRotation: nextRotation,
    });
    onRotationChange?.(nextRotation);
  };

  useEffect(() => {
    if (!card || closing || !hasControls) return;
    const handleKeyDown = (event: KeyboardEvent): void => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (isEditableEventTarget(event.target)) return;
      const key = event.key.toLowerCase();
      if (key === "f" && hasBackFace) {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) toggleFlip();
      } else if (key === "r" && rotationStep !== null) {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) toggleRotate();
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  });

  const isSideways = effectiveRotation === 90 || effectiveRotation === 270;
  const bottom = hasControls || hasActions;
  const [viewport, setViewport] = useState(() => ({
    width: window.innerWidth,
    height: window.innerHeight,
  }));
  const open = !!card;
  useLayoutEffect(() => {
    if (!open) return;
    const resize = () =>
      setViewport({ width: window.innerWidth, height: window.innerHeight });
    resize();
    window.addEventListener("resize", resize);
    return () => window.removeEventListener("resize", resize);
  }, [open]);
  const stacked =
    (hasDetails || bottom) &&
    (viewport.width <= 699 ||
      (viewport.width <= 960 && viewport.height <= 520));
  const dockActions = stacked && hasActions;
  // The panel can mount after the overlay opens. Measure the mounted node
  // so the first inspection has the same bounds as later inspections.
  const [below, setBelow] = useState<HTMLDivElement | null>(null);
  const [panelHeight, setPanelHeight] = useState(0);
  useLayoutEffect(() => {
    if (!open || !stacked || !below) return;
    const measure = () => setPanelHeight(below.offsetHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(below);
    return () => observer.disconnect();
  }, [open, stacked, cardIdentity, below]);
  const clearance = bottom
    ? Math.min(184, 124 + viewport.height * 0.085)
    : 100;
  const options = {
    maxWidth:
      hasDetails && !stacked
        ? isSideways
          ? Math.min(480, Math.round((viewport.width - 478) * 0.717))
          : Math.min(440, viewport.width - 478)
        : isSideways
          ? 480
          : 440,
    verticalClearance: dockActions
      ? panelHeight + 48
      : stacked && panelHeight > 0
        ? Math.min(panelHeight * 2 + 36, viewport.height * 0.6)
        : clearance,
    rotated: isSideways,
    sourceRotated: sourceRotation % 180 !== 0,
  };
  const liveElementRect =
    !sourceRect && liftedElement && liftedElement.isConnected
      ? liftedElement.getBoundingClientRect()
      : null;
  const resolvedSourceRect =
    sourceRect ??
    (liveElementRect && liveElementRect.width > 0 && liveElementRect.height > 0
      ? liveElementRect
      : !isOpen
        ? liftState.retainedRect
        : null);
  const measured = computeZoomOrigin(
    resolvedSourceRect ??
      new DOMRect(viewport.width / 2 - 40, viewport.height / 2 - 56, 80, 112),
    options,
  );
  const effectiveOrigin =
    origin && !resolvedSourceRect
      ? {
          ...origin,
          width: measured.width,
          scale: (origin.width * origin.scale) / measured.width,
        }
      : measured;
  const top = Math.round(measured.width * (isSideways ? 0.56 : 0.775));
  const initialRotateOffset = card
    ? sourceRotation - (effectiveRotation === 270 ? -90 : effectiveRotation)
    : 0;

  const tools =
    card && hasControls ? (
      <>
        {hasBackFace && (
          <button
            type="button"
            className={s.controlButton}
            aria-pressed={effectiveFlipped}
            onClick={toggleFlip}
          >
            <RefreshCw className={s.controlIcon} aria-hidden="true" />
            <span>{effectiveFlipped ? "Show front" : "Flip card"}</span>
            <kbd className={s.keyHint} aria-hidden="true">
              F
            </kbd>
          </button>
        )}
        {rotationStep !== null && (
          <button
            type="button"
            className={s.controlButton}
            aria-pressed={effectiveRotation === rotationStep}
            onClick={toggleRotate}
          >
            <RotateIcon className={s.controlIcon} aria-hidden="true" />
            <span>{rotationLabel}</span>
            <kbd className={s.keyHint} aria-hidden="true">
              R
            </kbd>
          </button>
        )}
      </>
    ) : undefined;
  // Use the same controls and clearance on every surface unless the match
  // actually contributes extra details or actions.
  const contextualPanel = (hasActions || hasDetails) && panel;
  const panelContent = contextualPanel
    ? contextualPanel({
        width: isSideways
          ? Math.round(measured.width / 0.717)
          : measured.width,
        top,
        stacked,
        tools,
      })
    : tools && <div className={s.controlsBar}>{tools}</div>;
  const belowCard = (hasDetails || bottom) && (
    <div
      ref={setBelow}
      className={contextualPanel && !stacked ? s.sidePanel : s.panel}
      style={
        dockActions
          ? { bottom: 0 }
          : {
              top:
                contextualPanel && !stacked
                  ? undefined
                  : `calc(50% + ${top}px)`,
            }
      }
      onClick={(event) => event.stopPropagation()}
    >
      {panelContent}
    </div>
  );

  const handleStageExitComplete = (): void => {
    setLiftState((current) =>
      current.retainedElement !== null || current.retainedRect !== null
        ? {
            wasOpen: false,
            activeElement: null,
            retainedElement: null,
            retainedRect: null,
          }
        : current,
    );
    onExitComplete?.();
  };

  return (
    <StageZoomOverlay
      isOpen={isOpen}
      {...(onArrive ? { onArrive } : {})}
      ariaLabel={card?.name ?? ""}
      origin={effectiveOrigin}
      centerOffset={
        hasActions && hasDetails && !stacked
          ? -Math.min(200, viewport.width * 0.18)
          : 0
      }
      centerOffsetY={dockActions ? -panelHeight / 2 : 0}
      initialRotateOffset={initialRotateOffset}
      sideways={isSideways}
      onClose={onClose}
      onExitComplete={handleStageExitComplete}
      {...(onStep ? { onStep } : {})}
      belowCard={belowCard}
      portal={portal}
      portalTarget={portalTarget}
    >
      {card && (
        <ZoomCardFace
          fallback={fallback}
          card={{
            ...card,
            backUrl: resolvedBackUrl,
            flipped: effectiveFlipped,
            rotation: effectiveRotation,
          }}
        />
      )}
    </StageZoomOverlay>
  );
}

/** The interactive printing used by menu card zoom. */
export function ZoomCardFace({
  card,
  fallback,
}: {
  card: CardZoomCard;
  fallback?: ReactNode;
}): ReactElement {
  const fallbackRef = useRef<HTMLDivElement>(null);
  const flipResolution = resolveCardFlipPreview({
    url: card.url,
    backUrl: card.backUrl,
    layout: card.layout,
    rulesText: card.rulesText,
    name: card.name,
  });
  const effectiveRotation = resolveZoomCardRotation({
    ...card,
    layout: flipResolution.layout,
  });
  const resolvedBackUrl = flipResolution.backUrl;
  const isFlipped = Boolean(card.flipped && flipResolution.canFlip);
  const faceNames = splitFaceNames(card.name);
  const activeUrl = isFlipped ? resolvedBackUrl : card.url;

  return (
    <div
      className={`${s.cardFrame} ${grip}`}
      data-zoom-card=""
      data-card-cursor={resolveMenuCardCursor({
        targetKind: "card",
        interactive: true,
      })}
      style={{ touchAction: !activeUrl && fallback ? "pan-y" : "none" }}
      data-rotation={effectiveRotation || undefined}
    >
      {!activeUrl && fallback ? (
        <div
          className={tiltSurface}
          data-card-tilt=""
          {...cardTilt(fallbackRef, 1.02, { mode: "inspect" })}
        >
          <div ref={fallbackRef} data-card-face="">
            {fallback}
          </div>
        </div>
      ) : (
        <CardPreviewFace
          key={`${card.url ?? ""}|${resolvedBackUrl ?? ""}`}
          flipped={isFlipped}
          url={flipResolution.canFlip ? card.url : activeUrl}
          backUrl={resolvedBackUrl}
          name={faceNames.front}
          backName={card.backName ?? faceNames.back ?? card.name}
          finish={card.finish}
          setCode={card.setCode}
          collectorNumber={card.collectorNumber}
          layout={flipResolution.layout}
          promoTypes={card.promoTypes}
          neonColor={card.neonColor}
          patternKind={card.patternKind}
          serialNumber={card.serialNumber}
          borderColor={card.borderColor}
          squareCorners={card.squareCorners}
          wearTier={card.wearTier}
          wearSeed={card.wearSeed}
          contentWarning={card.contentWarning}
          interactiveFoil
          hideFinishTag
          loading="eager"
        />
      )}
    </div>
  );
}
