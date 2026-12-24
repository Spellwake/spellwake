import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
} from "react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { CardFace } from "./CardFace";
import { turn } from "./card-interaction.css";
import { computeMenuFlipPose } from "./card-tilt";

const FLIP_DURATION_MS = 340;

/**
 * Key by printing. Drives 180° DFC card flips directly from
 * `@spellwake/game-scene/physical-card`'s `computePhysicalFlipPose`.
 *
 * When hosted on the shared pooled 3D WebGL physical card stage with both front
 * and back printings, delegates the 180° rotation directly into the Three.js
 * physical card rig (true 3D perspective, cardstock edge thickness, zero
 * mid-flip stage teardown). Falls back seamlessly to CSS 3D `rotateY` only
 * when WebGL2 is unavailable or when a caller swaps single-face URLs directly.
 */
export function CardPreviewFace({
  flipped,
  url,
  backUrl,
  name,
  backName,
  interactiveFoil,
  onStageFallbackChange,
  ...props
}: Omit<ComponentProps<typeof CardFace>, "flipped" | "backUrl"> & {
  flipped: boolean;
  backUrl?: string | null | undefined;
  backName?: string | null | undefined;
}) {
  const motion = useAllowsControlMotion();
  const [webglFallback, setWebglFallback] = useState(false);
  const handleStageFallback = useCallback(
    (fallback: boolean) => {
      setWebglFallback(fallback);
      onStageFallbackChange?.(fallback);
    },
    [onStageFallbackChange],
  );

  const usePhysical3DFlip = Boolean(
    interactiveFoil && backUrl && !webglFallback,
  );
  const activeUrl = flipped && backUrl ? backUrl : url;
  const activeName = flipped && backName ? backName : name;

  const [shown, setShown] = useState({ url: activeUrl, name: activeName });
  const turnRef = useRef<HTMLDivElement>(null);
  const previousFlippedRef = useRef(flipped);
  const progressRef = useRef(1);
  const isFlippingRef = useRef(false);
  const latestFaceRef = useRef({ url: activeUrl, name: activeName });
  latestFaceRef.current = { url: activeUrl, name: activeName };

  // Keep settled face props in sync without canceling an in-flight CSS fallback rAF.
  useLayoutEffect(() => {
    if (usePhysical3DFlip) {
      if (turnRef.current) turnRef.current.style.transform = "";
      return;
    }
    if (isFlippingRef.current && motion) return;
    setShown((current) =>
      current.url === activeUrl && current.name === activeName
        ? current
        : { url: activeUrl, name: activeName },
    );
  }, [activeUrl, activeName, motion, usePhysical3DFlip]);

  useLayoutEffect(() => {
    const el = turnRef.current;
    const prevFlipped = previousFlippedRef.current;

    if (usePhysical3DFlip) {
      previousFlippedRef.current = flipped;
      progressRef.current = 1;
      isFlippingRef.current = false;
      if (el) el.style.transform = "";
      return;
    }

    if (prevFlipped === flipped || !motion) {
      previousFlippedRef.current = flipped;
      progressRef.current = 1;
      isFlippingRef.current = false;
      const latest = latestFaceRef.current;
      setShown((current) =>
        current.url === latest.url && current.name === latest.name
          ? current
          : latest,
      );
      if (el) el.style.transform = "";
      return;
    }

    previousFlippedRef.current = flipped;
    isFlippingRef.current = true;
    const targetFace = flipped ? "back" : "front";
    const initialProgress =
      progressRef.current < 1 ? Math.max(0, 1 - progressRef.current) : 0;
    const startTime = performance.now() - initialProgress * FLIP_DURATION_MS;
    let swapped = false;
    let rafId = 0;

    const tick = (now: number): void => {
      const progress = Math.min(1, (now - startTime) / FLIP_DURATION_MS);
      progressRef.current = progress;
      const flipPose = computeMenuFlipPose(targetFace, progress, {
        reducedMotion: false,
      });

      const shouldShowTarget =
        targetFace === "back" ? flipPose.showBack : !flipPose.showBack;
      if (!swapped && shouldShowTarget) {
        swapped = true;
        const nextFace = latestFaceRef.current;
        setShown((current) =>
          current.url === nextFace.url && current.name === nextFace.name
            ? current
            : nextFace,
        );
      }

      if (turnRef.current) {
        turnRef.current.style.transform = flipPose.cssTransform;
      }

      if (progress < 1) {
        rafId = window.requestAnimationFrame(tick);
      } else {
        isFlippingRef.current = false;
        const nextFace = latestFaceRef.current;
        setShown((current) =>
          current.url === nextFace.url && current.name === nextFace.name
            ? current
            : nextFace,
        );
        if (turnRef.current) {
          turnRef.current.style.transform = "";
        }
      }
    };

    tick(performance.now());
    return () => {
      isFlippingRef.current = false;
      window.cancelAnimationFrame(rafId);
      if (turnRef.current) {
        turnRef.current.style.transform = "";
      }
    };
  }, [flipped, motion, usePhysical3DFlip]);

  return (
    <div ref={turnRef} className={turn}>
      <CardFace
        {...props}
        {...(interactiveFoil !== undefined ? { interactiveFoil } : {})}
        onStageFallbackChange={handleStageFallback}
        {...(usePhysical3DFlip
          ? {
              url,
              backUrl,
              flipped,
              name: activeName,
            }
          : {
              url: shown.url,
              name: shown.name,
            })}
      />
    </div>
  );
}
