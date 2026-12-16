import { useEffect, useRef, useState, type ReactElement, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";
import { motionLanguage as m } from "../../lib/motion";
import { CardFace } from "./CardFace";
import * as s from "./card-zoom-overlay.css";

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
  url: string | null;
  name: string;
  finish?: string | null | undefined;
  setCode?: string | null | undefined;
  layout?: string | null | undefined;
  collectorNumber?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
  serialNumber?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
  rotation?: 0 | 90 | 180 | 270;
};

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
    /** Maximum zoomed width in CSS pixels (default 440). */
    maxWidth?: number;
    /** Extra room below the tilted card for match controls. */
    verticalClearance?: number;
  },
): CardZoomOrigin {
  const aspectRatio = options?.aspectRatio ?? 0.717;
  const maxWidth = options?.maxWidth ?? 440;
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  const vx = window.innerWidth / 2;
  const vy = window.innerHeight / 2;
  const targetWidth = Math.round(
    Math.min(
      maxWidth,
      window.innerWidth * 0.84,
      Math.max(1, window.innerHeight - (options?.verticalClearance ?? 100)) * aspectRatio,
    ),
  );
  return {
    dx: cx - vx,
    dy: cy - vy,
    scale: rect.width / Math.max(1, targetWidth),
    width: targetWidth,
  };
}

/** Card-proportioned alias for `computeZoomOrigin`. */
export function computeCardZoomOrigin(rect: DOMRect): CardZoomOrigin {
  return computeZoomOrigin(rect, { aspectRatio: 0.717, maxWidth: 440 });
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
    }
  }, [useTopLayer, isOpen]);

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
            style={{ width: origin?.width ?? 420 }}
            initial={
              reduce
                ? false
                : {
                    x: origin?.dx ?? 0,
                    y: origin?.dy ?? 0,
                    scale: origin?.scale ?? 0.5,
                  }
            }
            animate={{ x: 0, y: 0, scale: 1 }}
            exit={
              reduce
                ? { opacity: 0, transition: { duration: 0 } }
                : {
                    x: origin?.dx ?? 0,
                    y: origin?.dy ?? 0,
                    scale: origin?.scale ?? 0.5,
                    transition: {
                      duration: 0.24,
                      ease: [0.22, 1, 0.36, 1],
                    },
                  }
            }
            transition={{
              duration: reduce ? 0 : 0.26,
              ease: [0.22, 1, 0.36, 1],
            }}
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
 */
export function CardZoomOverlay({
  card,
  origin,
  onClose,
  onExitComplete,
  onStep,
  portal = true,
  portalTarget,
}: {
  card: CardZoomCard | null;
  origin: CardZoomOrigin | null;
  onClose: () => void;
  onExitComplete?: () => void;
  /** Optional Left/Right arrow navigation while zoomed (used by PackOpening). */
  onStep?: (delta: -1 | 1) => void;
  portal?: boolean;
  portalTarget?: Element | null | undefined;
}): ReactElement | null {
  return (
    <StageZoomOverlay
      isOpen={card !== null}
      ariaLabel={card?.name ?? ""}
      origin={origin}
      onClose={onClose}
      {...(onExitComplete ? { onExitComplete } : {})}
      {...(onStep ? { onStep } : {})}
      portal={portal}
      portalTarget={portalTarget}
    >
      {card && <ZoomCardFace card={card} />}
    </StageZoomOverlay>
  );
}

/** The interactive printing shared by menu zoom and the table inspector. */
export function ZoomCardFace({ card }: { card: CardZoomCard }): ReactElement {
  return (
    <div
      className={s.cardFrame}
      data-zoom-card=""
      style={{ touchAction: "none" }}
      data-rotation={card.rotation || undefined}
    >
      <CardFace
        url={card.url}
        name={card.name}
        finish={card.finish}
        setCode={card.setCode}
        collectorNumber={card.collectorNumber}
        layout={card.layout}
        promoTypes={card.promoTypes}
        neonColor={card.neonColor}
        patternKind={card.patternKind}
        serialNumber={card.serialNumber}
        borderColor={card.borderColor}
        squareCorners={card.squareCorners}
        interactiveFoil
        hideFinishTag
        loading="eager"
      />
    </div>
  );
}
