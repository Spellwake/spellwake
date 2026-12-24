import { useLayoutEffect, useRef, useState, type ComponentProps } from "react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { CardFace } from "./CardFace";
import { turn } from "./card-interaction.css";
import { computeMenuFlipPose } from "./card-tilt";

const FLIP_DURATION_MS = 340;

/**
 * Key by printing. Drives 180° DFC card flips directly from
 * `@spellwake/game-scene/physical-card`'s `computePhysicalFlipPose`, swapping
 * faces at the exact 90° edge-on plane and supporting smooth mid-flip reversals.
 */
export function CardPreviewFace({
  flipped,
  url,
  name,
  ...props
}: ComponentProps<typeof CardFace> & { flipped: boolean }) {
  const motion = useAllowsControlMotion();
  const [shown, setShown] = useState({ url, name });
  const turnRef = useRef<HTMLDivElement>(null);
  const previousFlippedRef = useRef(flipped);
  const progressRef = useRef(1);
  const isFlippingRef = useRef(false);
  const latestFaceRef = useRef({ url, name });
  latestFaceRef.current = { url, name };

  // Keep settled face props in sync without canceling an in-flight flip rAF.
  useLayoutEffect(() => {
    if (isFlippingRef.current && motion) return;
    setShown((current) =>
      current.url === url && current.name === name ? current : { url, name },
    );
  }, [url, name, motion]);

  useLayoutEffect(() => {
    const el = turnRef.current;
    const prevFlipped = previousFlippedRef.current;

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
  }, [flipped, motion]);

  return (
    <div ref={turnRef} className={turn}>
      <CardFace {...props} {...shown} />
    </div>
  );
}
