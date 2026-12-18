import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { RefreshCw } from "@spellwake/ui/icons";
import {
  inspectionLayout,
  zoomRotationStep,
  resolveBackFaceUrl,
  splitFaceNames,
  type CardBorderColor,
  type NeonInkColor,
  type PatternFoilKind,
} from "../../cosmetics/card-foils";
import { CardFace, type ArtState } from "./CardFace";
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
  collectorNumber,
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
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
  collectorNumber?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
  serialNumber?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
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
  const layout = inspectionLayout(rawLayout, undefined, name);
  const frameRef = useRef<HTMLDivElement>(null);
  const resolvedBackUrl =
    backUrl ??
    resolveBackFaceUrl({
      layout,
      imageUrl: url,
    });
  const hasBackFace = Boolean(resolvedBackUrl && resolvedBackUrl !== url);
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
  const effectiveRotation: 0 | 90 | 180 | 270 = rotationStep === null
    ? resolveZoomCardRotation({ layout, typeLine, flipped: effectiveFlipped })
    : isControlledRotation
    ? (rotation ?? 0)
    : localRotation;

  const { RotateIcon, rotationLabel } = rotationControl(rotationStep, effectiveRotation);
  const faceNames = splitFaceNames(name);
  // If the caller manages flip and already swapped `url` (no distinct backUrl),
  // keep `url` as-is; otherwise switch between front (`url`) and `resolvedBackUrl`.
  const activeUrl =
    effectiveFlipped && hasBackFace ? resolvedBackUrl : url;
  const activeName =
    effectiveFlipped && hasBackFace
      ? (backName ?? faceNames.back ?? name)
      : faceNames.front;

  const [displayedUrl, setDisplayedUrl] = useState(activeUrl);
  const [displayedName, setDisplayedName] = useState(activeName);
  const [flipPhase, setFlipPhase] = useState<"idle" | "out" | "prep" | "in">(
    "idle",
  );
  const [isZoomed, setIsZoomed] = useState(false);
  const [isLifted, setIsLifted] = useState(false);
  const [zoomOrigin, setZoomOrigin] = useState<CardZoomOrigin | null>(null);
  const prevFlippedRef = useRef(effectiveFlipped);
  const prevCardKeyRef = useRef(cardKey);
  const flippingRef = useRef(false);
  const latestPropsRef = useRef({ activeUrl, activeName });
  latestPropsRef.current = { activeUrl, activeName };
  const canZoom =
    (zoomable ?? (interactiveFoil && size !== "dialog")) &&
    Boolean(displayedUrl);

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
    if (!flippingRef.current && prevFlippedRef.current === effectiveFlipped) {
      setDisplayedUrl(activeUrl);
      setDisplayedName(activeName);
    }
  }, [activeUrl, activeName]);

  useEffect(() => {
    if (!flippingRef.current && prevFlippedRef.current === effectiveFlipped) {
      setIsZoomed(false);
      setIsLifted(false);
    }
  }, [canZoom, url]);

  const zoomRotation = resolveZoomCardRotation({
    rotation: effectiveRotation || undefined,
    layout,
    typeLine,
    flipped: effectiveFlipped,
  });

  const openZoom = (): void => {
    if (!canZoom || !frameRef.current) return;
    const isSideways = zoomRotation === 90 || zoomRotation === 270;
    const sourceRotated = effectiveRotation === 90 || effectiveRotation === 270;
    const hasZoomControls = hasBackFace || rotationStep !== null;
    setZoomOrigin(
      computeCardZoomOrigin(frameRef.current.getBoundingClientRect(), {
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

  useEffect(() => {
    const cardChanged = prevCardKeyRef.current !== cardKey;
    prevCardKeyRef.current = cardKey;
    if (cardChanged) {
      prevFlippedRef.current = effectiveFlipped;
      flippingRef.current = false;
      setFlipPhase("idle");
      setDisplayedUrl(latestPropsRef.current.activeUrl);
      setDisplayedName(latestPropsRef.current.activeName);
      return;
    }
    if (prevFlippedRef.current === effectiveFlipped) return;
    prevFlippedRef.current = effectiveFlipped;
    const prefersReduced =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (prefersReduced) {
      setDisplayedUrl(latestPropsRef.current.activeUrl);
      setDisplayedName(latestPropsRef.current.activeName);
      return;
    }

    flippingRef.current = true;
    setFlipPhase("out");
    let rafId: number | null = null;
    const midTimer = window.setTimeout(() => {
      setDisplayedUrl(latestPropsRef.current.activeUrl);
      setDisplayedName(latestPropsRef.current.activeName);
      setFlipPhase("prep");
      rafId = window.requestAnimationFrame(() => {
        rafId = window.requestAnimationFrame(() => {
          setFlipPhase("in");
        });
      });
    }, 155);
    const endTimer = window.setTimeout(() => {
      flippingRef.current = false;
      setFlipPhase("idle");
      setDisplayedUrl(latestPropsRef.current.activeUrl);
      setDisplayedName(latestPropsRef.current.activeName);
    }, 390);
    return () => {
      window.clearTimeout(midTimer);
      window.clearTimeout(endTimer);
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      flippingRef.current = false;
      setFlipPhase("idle");
    };
  }, [effectiveFlipped, url, resolvedBackUrl]);

  const flipStyle =
    flipPhase === "out"
      ? {
          transform: "perspective(1200px) rotateY(90deg) scale(1.03)",
          transition: "transform 150ms cubic-bezier(0.4, 0, 1, 1)",
        }
      : flipPhase === "prep"
        ? {
            transform: "perspective(1200px) rotateY(-90deg) scale(1.03)",
            transition: "none",
          }
        : flipPhase === "in"
          ? {
              transform: "perspective(1200px) rotateY(0deg) scale(1)",
              transition: "transform 190ms cubic-bezier(0, 0, 0.2, 1)",
            }
          : undefined;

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
        className={s.frame}
        data-size={size !== "default" ? size : undefined}
        data-rotation={effectiveRotation || undefined}
        data-zoomable={canZoom ? "true" : undefined}
        data-lifted={isLifted ? "true" : undefined}
        role={canZoom ? "button" : undefined}
        tabIndex={canZoom ? 0 : undefined}
        aria-label={canZoom ? `Inspect ${displayedName}` : undefined}
        onClick={canZoom ? openZoom : undefined}
        onKeyDown={canZoom ? handleFrameKeyDown : undefined}
      >
        <div className={s.flipper} style={flipStyle}>
          <CardFace
            url={displayedUrl}
            name={displayedName}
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
            interactiveFoil={interactiveFoil}
            hideFinishTag={hideFinishTag}
            reportStatus={reportStatus}
            pending={pending}
            loading="eager"
            {...(onStateChange ? { onStateChange } : {})}
          />
        </div>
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
                url: hasBackFace ? url : displayedUrl,
                backUrl: resolvedBackUrl,
                name,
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
                rotation: effectiveRotation || undefined,
              }
            : null
        }
        origin={zoomOrigin}
        sourceRotation={effectiveRotation}
        onFlippedChange={hasBackFace ? setFlippedState : undefined}
        onRotationChange={setRotationState}
        onClose={() => setIsZoomed(false)}
        onExitComplete={() => setIsLifted(false)}
      />
    </div>
  );
}
