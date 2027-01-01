import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { RefreshCw } from "@spellwake/ui/icons";
import type { CardWearTierId } from "@spellwake/booster-pack";
import {
  zoomRotationStep,
  splitFaceNames,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import type { ArtState } from "./CardFace";
import { CardPreviewFace } from "./CardPreviewFace";
import { CardInteractionController } from "@spellwake/game-scene/physical-card";
import { grip } from "./card-interaction.css";
import { resolveMenuCardCursor } from "./card-tilt";
import { resolveCardFlipPreview } from "./card-preview-policy";
import {
  CardZoomOverlay,
  computeCardZoomOrigin,
  resolveZoomCardRotation,
  rotationControl,
  type CardZoomOrigin,
} from "./CardZoomOverlay";
import * as s from "./card-preview-stage.css";

export type CardPreviewSize = "default" | "compact" | "dialog" | "builder";

/**
 * Canonical centered 3D card preview stage used across Collection, Deck
 * Builder, and Marketplace inspectors. Always mounts the interactive 3D WebGL2
 * card model with consistent breathing room so tilted corners never clip.
 *
 * Separates outer Z-rotation from inner Y-axis 3D flip so orientation-changing
 * cards (such as Battles transforming from landscape 90° to portrait 0°) flip
 * and rotate smoothly at the same time.
 */
export function CardPreviewStage({
  url,
  backUrl,
  name,
  backName,
  finish,
  setCode,
  layout: rawLayout,
  typeLine,
  rulesText,
  collectorNumber,
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
  wearTier,
  wearSeed,
  contentWarning = false,
  hideFinishTag = false,
  reportStatus = false,
  pending = false,
  rotation,
  flipped,
  onFlippedChange,
  onRotationChange,
  showControls = false,
  size = "default",
  interactiveFoil = true,
  zoomable,
  onStateChange,
}: {
  url: string | null;
  /** Optional back-face URL (auto-derived for official Scryfall DFC layouts when omitted). */
  backUrl?: string | null | undefined;
  name: string;
  backName?: string | null | undefined;
  finish?: string | null | undefined;
  setCode?: string | null | undefined;
  layout?: string | null | undefined;
  typeLine?: string | null | undefined;
  rulesText?: string | null | undefined;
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
  hideFinishTag?: boolean;
  reportStatus?: boolean;
  /** True while the host is still resolving/baking `url`. */
  pending?: boolean;
  rotation?: 0 | 90 | 180 | 270 | undefined;
  /** Toggle to trigger a 3D Y-axis card flip animation (front <-> back face). */
  flipped?: boolean | undefined;
  /** Sync callback invoked when the card is flipped via inline controls or click-to-zoom. */
  onFlippedChange?: ((next: boolean) => void) | undefined;
  /** Sync callback invoked when the card is rotated via inline controls or click-to-zoom. */
  onRotationChange?: ((next: 0 | 90 | 180 | 270) => void) | undefined;
  /** Render quiet Flip / Rotate controls below the card whenever the card supports them. */
  showControls?: boolean;
  size?: CardPreviewSize;
  /** Set false while an overlay flight animation is in progress to avoid WebGL setup stalls. */
  interactiveFoil?: boolean;
  /** Allow clicking the card to lift and zoom it to the center of the viewport. Defaults to true when interactive and not already in a dialog. */
  zoomable?: boolean;
  onStateChange?: (state: ArtState) => void;
}): ReactElement {
  const flipResolution = resolveCardFlipPreview({
    url,
    backUrl,
    layout: rawLayout,
    rulesText,
    name,
  });
  const layout = flipResolution.layout;
  const resolvedBackUrl = flipResolution.backUrl;
  const hasBackFace = flipResolution.canFlip;
  const frameRef = useRef<HTMLDivElement>(null);
  const cardKey = `${url ?? ""}|${resolvedBackUrl ?? ""}`;
  const isControlledFlip = flipped !== undefined;
  const isControlledRotation = rotation !== undefined;
  const [localView, setLocalView] = useState<{
    key: string;
    flipped: boolean;
    rotation: 0 | 90 | 180 | 270;
  }>({ key: cardKey, flipped: false, rotation: 0 });
  const localFlipped = localView.key === cardKey ? localView.flipped : false;
  const localRotation: 0 | 90 | 180 | 270 =
    localView.key === cardKey ? localView.rotation : 0;

  const effectiveFlipped = isControlledFlip
    ? Boolean(flipped)
    : hasBackFace && localFlipped;
  const rotationStep = zoomRotationStep(layout, typeLine, effectiveFlipped);
  const effectiveRotation: 0 | 90 | 180 | 270 =
    rotationStep === null
      ? resolveZoomCardRotation({ layout, typeLine, flipped: effectiveFlipped })
      : isControlledRotation
        ? (rotation ?? 0)
        : localRotation;

  const { RotateIcon, rotationLabel } = rotationControl(
    rotationStep,
    effectiveRotation,
  );
  const faceNames = splitFaceNames(name);
  // If the caller manages flip and already swapped `url` (no distinct backUrl),
  // keep `url` as-is; otherwise switch between front (`url`) and `resolvedBackUrl`.
  const activeUrl = effectiveFlipped && hasBackFace ? resolvedBackUrl : url;
  const activeName =
    effectiveFlipped && hasBackFace
      ? (backName ?? faceNames.back ?? name)
      : faceNames.front;

  const [isZoomed, setIsZoomed] = useState(false);
  const [isLifted, setIsLifted] = useState(false);
  const [isHeld, setIsHeld] = useState(false);
  const [zoomOrigin, setZoomOrigin] = useState<CardZoomOrigin | null>(null);
  const [zoomSourceRect, setZoomSourceRect] = useState<DOMRect | null>(null);
  const [zoomPortalTarget, setZoomPortalTarget] = useState<Element | null>(null);
  const interactionRef = useRef<CardInteractionController | null>(null);
  if (!interactionRef.current) {
    interactionRef.current = new CardInteractionController();
  }
  const activePointerIdRef = useRef<number | null>(null);
  const lastMoveMsRef = useRef<number>(0);
  const pointerCleanupRef = useRef<(() => void) | null>(null);
  const canZoom =
    (zoomable ?? (interactiveFoil && size !== "dialog")) && Boolean(activeUrl);

  const setFlippedState = (next: boolean): void => {
    const nextStep = zoomRotationStep(layout, typeLine, next);
    const shouldClearRotation =
      effectiveRotation !== 0 && nextStep !== effectiveRotation;
    if (!isControlledFlip || (!isControlledRotation && shouldClearRotation)) {
      setLocalView({
        key: cardKey,
        flipped: isControlledFlip ? localFlipped : next,
        rotation:
          !isControlledRotation && shouldClearRotation ? 0 : localRotation,
      });
    }
    onFlippedChange?.(next);
    if (shouldClearRotation) {
      onRotationChange?.(0);
    }
  };

  const setRotationState = (next: 0 | 90 | 180 | 270): void => {
    if (!isControlledRotation) {
      setLocalView({
        key: cardKey,
        flipped: localFlipped,
        rotation: next,
      });
    }
    onRotationChange?.(next);
  };

  useEffect(() => {
    setIsZoomed(false);
    setIsLifted(false);
    setIsHeld(false);
    setZoomSourceRect(null);
    setZoomPortalTarget(null);
    activePointerIdRef.current = null;
    pointerCleanupRef.current?.();
    pointerCleanupRef.current = null;
    interactionRef.current?.reset();
    return () => {
      pointerCleanupRef.current?.();
      pointerCleanupRef.current = null;
    };
  }, [canZoom, cardKey]);

  const zoomRotation = resolveZoomCardRotation({
    rotation: effectiveRotation || undefined,
    layout,
    typeLine,
    flipped: effectiveFlipped,
  });

  const openZoom = (): void => {
    if (!canZoom || !frameRef.current) return;
    const rect = frameRef.current.getBoundingClientRect();
    const isSideways = zoomRotation === 90 || zoomRotation === 270;
    const sourceRotated = effectiveRotation === 90 || effectiveRotation === 270;
    const hasZoomControls = hasBackFace || rotationStep !== null;
    setZoomPortalTarget(frameRef.current.closest("dialog"));
    setZoomSourceRect(rect);
    setZoomOrigin(
      computeCardZoomOrigin(rect, {
        rotated: isSideways,
        sourceRotated,
        verticalClearance: hasZoomControls ? 156 : 100,
      }),
    );
    setIsLifted(true);
    setIsZoomed(true);
  };

  const handleFrameKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (!canZoom) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      openZoom();
    }
  };

  return (
    <div
      className={
        size === "compact"
          ? `${s.stage} ${s.stageCompact}`
          : size === "builder"
            ? `${s.stage} ${s.stageBuilder}`
            : s.stage
      }
    >
      <div
        ref={frameRef}
        className={canZoom || interactiveFoil ? `${s.frame} ${grip}` : s.frame}
        data-card-cursor={
          canZoom || interactiveFoil
            ? resolveMenuCardCursor({
                targetKind: "card",
                held: isHeld,
                interactive: true,
              })
            : undefined
        }
        data-card-preview-frame={canZoom ? "active" : undefined}
        data-size={size !== "default" ? size : undefined}
        data-rotation={effectiveRotation || undefined}
        data-zoomable={canZoom ? "true" : undefined}
        data-lifted={isLifted ? "true" : undefined}
        role={canZoom ? "button" : undefined}
        tabIndex={canZoom ? 0 : undefined}
        aria-label={canZoom ? `Inspect ${activeName}` : undefined}
        onPointerDown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          if (!canZoom && !interactiveFoil) return;
          if (activePointerIdRef.current !== null) return;
          const pointerId = event.pointerId;
          activePointerIdRef.current = pointerId;
          const now = performance.now();
          lastMoveMsRef.current = now;
          interactionRef.current?.beginPointerDown({
            targetKind: "card",
            visualId: cardKey,
            pointerId,
            pointerType: event.pointerType,
            clientX: event.clientX,
            clientY: event.clientY,
            nowMs: now,
          });
          setIsHeld(true);
          // Track movement & release on window instead of capturing on the outer
          // frame so descendant FoilCardCanvas still receives pointermove tilt.
          const onWindowMove = (moveEvent: globalThis.PointerEvent) => {
            if (activePointerIdRef.current !== moveEvent.pointerId) return;
            const moveNow = performance.now();
            const rect = frameRef.current?.getBoundingClientRect();
            interactionRef.current?.handlePointerMove({
              pointerId: moveEvent.pointerId,
              clientX: moveEvent.clientX,
              clientY: moveEvent.clientY,
              dtSec: Math.max(0.001, (moveNow - lastMoveMsRef.current) * 0.001),
              cardHalfWidthPx: Math.max(1, (rect?.width ?? 240) * 0.5),
              nowMs: moveNow,
            });
            lastMoveMsRef.current = moveNow;
          };
          const finish = (endEvent: globalThis.PointerEvent, cancelled: boolean) => {
            if (activePointerIdRef.current !== endEvent.pointerId) return;
            activePointerIdRef.current = null;
            cleanup();
            interactionRef.current?.endPointer(endEvent.pointerId, cancelled);
            setIsHeld(false);
          };
          const onWindowUp = (upEvent: globalThis.PointerEvent) => finish(upEvent, false);
          const onWindowCancel = (cancelEvent: globalThis.PointerEvent) =>
            finish(cancelEvent, true);
          const cleanup = () => {
            window.removeEventListener("pointermove", onWindowMove);
            window.removeEventListener("pointerup", onWindowUp);
            window.removeEventListener("pointercancel", onWindowCancel);
            if (pointerCleanupRef.current === cleanup) {
              pointerCleanupRef.current = null;
            }
          };
          pointerCleanupRef.current?.();
          pointerCleanupRef.current = cleanup;
          window.addEventListener("pointermove", onWindowMove, { passive: true });
          window.addEventListener("pointerup", onWindowUp);
          window.addEventListener("pointercancel", onWindowCancel);
        }}
        onPointerLeave={() => {
          if (activePointerIdRef.current === null) setIsHeld(false);
        }}
        onClick={
          canZoom
            ? (event) => {
                if (
                  interactionRef.current &&
                  !interactionRef.current.shouldAcceptCardClick(
                    cardKey,
                    event.detail === 0,
                  )
                ) {
                  return;
                }
                openZoom();
              }
            : undefined
        }
        onKeyDown={canZoom ? handleFrameKeyDown : undefined}
      >
        <CardPreviewFace
          key={cardKey}
          flipped={effectiveFlipped}
          url={hasBackFace ? url : activeUrl}
          backUrl={resolvedBackUrl}
          name={faceNames.front}
          backName={backName ?? faceNames.back ?? name}
          finish={finish}
          setCode={setCode}
          layout={layout}
          collectorNumber={collectorNumber}
          promoTypes={promoTypes}
          neonColor={neonColor}
          patternKind={patternKind}
          serialNumber={serialNumber}
          borderColor={borderColor}
          squareCorners={squareCorners}
          wearTier={wearTier}
          wearSeed={wearSeed}
          contentWarning={contentWarning}
          interactiveFoil={interactiveFoil && !isLifted}
          hideFinishTag={hideFinishTag}
          reportStatus={reportStatus}
          pending={pending}
          loading="eager"
          {...(onStateChange ? { onStateChange } : {})}
        />
      </div>
      {showControls && (hasBackFace || rotationStep !== null) && (
        <div className={s.controlsRow}>
          {hasBackFace && (
            <button
              type="button"
              className={s.controlButton}
              aria-pressed={effectiveFlipped}
              onClick={() => setFlippedState(!effectiveFlipped)}
            >
              <RefreshCw className={s.controlIcon} aria-hidden="true" />
              <span>{effectiveFlipped ? "Show front" : "Flip card"}</span>
            </button>
          )}
          {rotationStep !== null && (
            <button
              type="button"
              className={s.controlButton}
              aria-pressed={effectiveRotation === rotationStep}
              onClick={() =>
                setRotationState(
                  effectiveRotation === rotationStep ? 0 : rotationStep,
                )
              }
            >
              <RotateIcon className={s.controlIcon} aria-hidden="true" />
              <span>{rotationLabel}</span>
            </button>
          )}
        </div>
      )}
      <CardZoomOverlay
        card={
          isZoomed
            ? {
                url: hasBackFace ? url : activeUrl,
                backUrl: resolvedBackUrl,
                name,
                rulesText,
                backName,
                finish,
                setCode,
                layout,
                typeLine,
                flipped: effectiveFlipped,
                collectorNumber,
                promoTypes,
                neonColor,
                patternKind,
                serialNumber,
                borderColor,
                squareCorners,
                wearTier,
                wearSeed,
                contentWarning,
                rotation: effectiveRotation || undefined,
              }
            : null
        }
        origin={zoomOrigin}
        sourceRect={zoomSourceRect}
        sourceRotation={effectiveRotation}
        portalTarget={zoomPortalTarget}
        onFlippedChange={hasBackFace ? setFlippedState : undefined}
        onRotationChange={setRotationState}
        onClose={() => setIsZoomed(false)}
        onExitComplete={() => {
          setIsLifted(false);
          setZoomSourceRect(null);
          setZoomPortalTarget(null);
        }}
      />
    </div>
  );
}
