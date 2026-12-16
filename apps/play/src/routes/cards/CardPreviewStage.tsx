import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";
import { CardFace, type ArtState } from "./CardFace";
import {
  CardZoomOverlay,
  computeCardZoomOrigin,
  resolveZoomCardRotation,
  type CardZoomOrigin,
} from "./CardZoomOverlay";
import * as s from "./card-preview-stage.css";

export type CardPreviewSize = "default" | "compact" | "dialog" | "builder";

/**
 * Canonical centered 3D card preview stage used across Collection, Deck
 * Builder, and Marketplace inspectors. Always mounts the interactive 3D WebGL2
 * card model with consistent breathing room so tilted corners never clip.
 */
export function CardPreviewStage({
  url,
  name,
  finish,
  setCode,
  layout,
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
  rotation = 0,
  flipped = false,
  size = "default",
  interactiveFoil = true,
  zoomable,
  onStateChange,
}: {
  url: string | null;
  name: string;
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
  rotation?: 0 | 90 | 180 | 270;
  /** Toggle to trigger a 3D Y-axis card flip animation (front <-> back face). */
  flipped?: boolean;
  size?: CardPreviewSize;
  /** Set false while an overlay flight animation is in progress to avoid WebGL setup stalls. */
  interactiveFoil?: boolean;
  /** Allow clicking the card to lift and zoom it to the center of the viewport. Defaults to true when interactive and not already in a dialog. */
  zoomable?: boolean;
  onStateChange?: (state: ArtState) => void;
}): ReactElement {
  const frameRef = useRef<HTMLDivElement>(null);
  const [displayedUrl, setDisplayedUrl] = useState(url);
  const [displayedName, setDisplayedName] = useState(name);
  const [flipPhase, setFlipPhase] = useState<"idle" | "out" | "prep" | "in">(
    "idle",
  );
  const [isZoomed, setIsZoomed] = useState(false);
  const [isLifted, setIsLifted] = useState(false);
  const [zoomOrigin, setZoomOrigin] = useState<CardZoomOrigin | null>(null);
  const prevFlippedRef = useRef(flipped);
  const prevUrlForFlipRef = useRef(url);
  const flippingRef = useRef(false);
  const latestPropsRef = useRef({ url, name });
  latestPropsRef.current = { url, name };
  const canZoom = (zoomable ?? (interactiveFoil && size !== "dialog")) && Boolean(displayedUrl);

  useEffect(() => {
    if (!flippingRef.current) {
      setDisplayedUrl(url);
      setDisplayedName(name);
    }
  }, [url, name]);

  useEffect(() => {
    if (!flippingRef.current) {
      setIsZoomed(false);
      setIsLifted(false);
    }
  }, [canZoom, url]);

  const zoomRotation = resolveZoomCardRotation({
    rotation,
    layout,
    typeLine,
    flipped,
  });

  const openZoom = (): void => {
    if (!canZoom || !frameRef.current) return;
    const isSideways = zoomRotation === 90 || zoomRotation === 270;
    setZoomOrigin(
      computeCardZoomOrigin(frameRef.current.getBoundingClientRect(), {
        rotated: isSideways,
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
    const urlChanged = prevUrlForFlipRef.current !== url;
    prevUrlForFlipRef.current = url;
    if (prevFlippedRef.current === flipped) return;
    prevFlippedRef.current = flipped;
    const prefersReduced =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    // If the card itself changed alongside flipped resetting to false (switching
    // away from a flipped DFC), snap straight to the new card instead of flipping.
    if (prefersReduced || (urlChanged && !flipped)) {
      setDisplayedUrl(latestPropsRef.current.url);
      setDisplayedName(latestPropsRef.current.name);
      return;
    }

    flippingRef.current = true;
    setFlipPhase("out");
    let rafId: number | null = null;
    const midTimer = window.setTimeout(() => {
      setDisplayedUrl(latestPropsRef.current.url);
      setDisplayedName(latestPropsRef.current.name);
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
      setDisplayedUrl(latestPropsRef.current.url);
      setDisplayedName(latestPropsRef.current.name);
    }, 390);
    return () => {
      window.clearTimeout(midTimer);
      window.clearTimeout(endTimer);
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      flippingRef.current = false;
      setFlipPhase("idle");
    };
  }, [flipped]);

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
        data-rotation={rotation || undefined}
        data-zoomable={canZoom ? "true" : undefined}
        data-lifted={isLifted ? "true" : undefined}
        role={canZoom ? "button" : undefined}
        tabIndex={canZoom ? 0 : undefined}
        aria-label={canZoom ? `Inspect ${displayedName}` : undefined}
        onClick={canZoom ? openZoom : undefined}
        onKeyDown={canZoom ? handleFrameKeyDown : undefined}
        style={flipStyle}
      >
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
      <CardZoomOverlay
        card={
          isZoomed
            ? {
                url: displayedUrl,
                name: displayedName,
                finish,
                setCode,
                layout,
                typeLine,
                flipped,
                collectorNumber,
                promoTypes,
                neonColor,
                patternKind,
                serialNumber,
                borderColor,
                squareCorners,
                rotation: zoomRotation,
              }
            : null
        }
        origin={zoomOrigin}
        sourceRotation={rotation}
        onClose={() => setIsZoomed(false)}
        onExitComplete={() => setIsLifted(false)}
      />
    </div>
  );
}
