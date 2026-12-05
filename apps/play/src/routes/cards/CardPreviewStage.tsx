import { useEffect, useRef, useState, type ReactElement } from "react";
import type {
  CardBorderColor,
  NeonInkColor,
  PatternFoilKind,
} from "../../cosmetics/card-foils";
import { CardFace, type ArtState } from "./CardFace";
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
  promoTypes,
  neonColor,
  patternKind,
  serialNumber,
  borderColor,
  squareCorners = false,
  hideFinishTag = false,
  reportStatus = false,
  rotation = 0,
  flipped = false,
  size = "default",
  interactiveFoil = true,
  onStateChange,
}: {
  url: string | null;
  name: string;
  finish?: string | null | undefined;
  promoTypes?: readonly string[] | null | undefined;
  neonColor?: NeonInkColor | undefined;
  patternKind?: PatternFoilKind | undefined;
  serialNumber?: string | null | undefined;
  borderColor?: CardBorderColor | null | undefined;
  squareCorners?: boolean | undefined;
  hideFinishTag?: boolean;
  reportStatus?: boolean;
  rotation?: 0 | 90 | 180;
  /** Toggle to trigger a 3D Y-axis card flip animation (front <-> back face). */
  flipped?: boolean;
  size?: CardPreviewSize;
  /** Set false while an overlay flight animation is in progress to avoid WebGL setup stalls. */
  interactiveFoil?: boolean;
  onStateChange?: (state: ArtState) => void;
}): ReactElement {
  const [displayedUrl, setDisplayedUrl] = useState(url);
  const [displayedName, setDisplayedName] = useState(name);
  const [flipPhase, setFlipPhase] = useState<"idle" | "out" | "prep" | "in">(
    "idle",
  );
  const prevFlippedRef = useRef(flipped);
  const flippingRef = useRef(false);
  const latestPropsRef = useRef({ url, name });
  latestPropsRef.current = { url, name };

  useEffect(() => {
    if (!flippingRef.current) {
      setDisplayedUrl(url);
      setDisplayedName(name);
    }
  }, [url, name]);

  useEffect(() => {
    if (prevFlippedRef.current === flipped) return;
    prevFlippedRef.current = flipped;
    const prefersReduced =
      typeof window !== "undefined" &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (prefersReduced) {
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
        className={s.frame}
        data-size={size !== "default" ? size : undefined}
        data-rotation={rotation || undefined}
        style={flipStyle}
      >
        <CardFace
          url={displayedUrl}
          name={displayedName}
          finish={finish}
          promoTypes={promoTypes}
          neonColor={neonColor}
          patternKind={patternKind}
          serialNumber={serialNumber}
          borderColor={borderColor}
          squareCorners={squareCorners}
          interactiveFoil={interactiveFoil}
          hideFinishTag={hideFinishTag}
          reportStatus={reportStatus}
          loading="eager"
          {...(onStateChange ? { onStateChange } : {})}
        />
      </div>
    </div>
  );
}
