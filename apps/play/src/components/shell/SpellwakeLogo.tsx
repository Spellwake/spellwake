import { useEffect, useRef, useState, type ReactElement } from "react";
import lottie, { type AnimationItem } from "lottie-web/build/player/lottie_svg";
import { useAllowsControlMotion } from "@spellwake/ui";

const asset = (path: string): string => `${import.meta.env.BASE_URL}${path}`;

let morphDataPromise: Promise<unknown | null> | null = null;
let cachedMorphData: unknown | null = null;

function loadMorphData(): Promise<unknown | null> {
  if (cachedMorphData) return Promise.resolve(cachedMorphData);
  morphDataPromise ??= fetch(asset("logo-morph.json"))
    .then((response) => (response.ok ? response.json() : null))
    .then((data) => {
      cachedMorphData = data;
      return data;
    })
    .catch(() => null);
  return morphDataPromise;
}

// Preload the compositor-driven animated WebP immediately at module load so
// loading screens play the exact morph animation on frame 1 off the main thread.
if (typeof window !== "undefined") {
  const preload = new Image();
  preload.src = asset("logo-morph.webp");
}

const INTERACTIVE_SPEED = 1.15;
const LOADER_SPEED = 1.65;

/**
 * The approved Spellwake gold emblem.
 * - `mode="loader"`: runs the Lottie morph at a brisk loader cadence (`1.65x`),
 *   showing `logo-morph.webp` immediately on frame 1 while the Lottie JSON loads.
 * - `mode="interactive"` (default): uses the Lottie vector morph so hovering
 *   in the nav header plays forward and glides smoothly back to frame 0 on exit.
 */
export function SpellwakeLogo({
  active = false,
  mode = "interactive",
  halfCycleStep,
  className,
}: {
  /** Runs the continuous original-to-mirror morph animation while true. */
  active?: boolean;
  /** `"loader"` plays at a brisk loading cadence; `"interactive"` uses hover-driven Lottie. */
  mode?: "interactive" | "loader";
  /**
   * When set, each increment plays one half-cycle of the morph animation so the
   * mark alternates between original orientation (even) and inverted (odd).
   */
  halfCycleStep?: number;
  className?: string;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const isLoader = mode === "loader";
  const isStepped = halfCycleStep !== undefined;
  const playSpeed = isLoader ? LOADER_SPEED : INTERACTIVE_SPEED;
  const hostRef = useRef<HTMLSpanElement>(null);
  const animRef = useRef<AnimationItem | null>(null);
  // lottie-web's playSegments() mutates item.totalFrames to the segment length,
  // so capture the true full frame count once on mount.
  const fullFramesRef = useRef<number>(240);
  const activeRef = useRef(active);
  activeRef.current = active;
  const stepRef = useRef(halfCycleStep);
  const lastPlayedStepRef = useRef<number | undefined>(halfCycleStep);
  const [lottieReady, setLottieReady] = useState(false);

  useEffect(() => {
    if (!animate) return;
    const container = hostRef.current;
    if (!container) return;
    let cancelled = false;
    let item: AnimationItem | null = null;

    const mountAnimation = (animationData: unknown) => {
      if (cancelled || !animationData || !hostRef.current) return;
      item = lottie.loadAnimation({
        container: hostRef.current,
        renderer: "svg",
        loop: !isStepped,
        autoplay: false,
        animationData,
        rendererSettings: {
          preserveAspectRatio: "xMidYMid meet",
        },
      });
      const fullFrames = Math.max(2, Math.round(item.totalFrames));
      fullFramesRef.current = fullFrames;
      const midRest = Math.round(fullFrames * 0.45);
      const initialFrame =
        isStepped && Math.abs(stepRef.current ?? 0) % 2 === 1 ? midRest : 0;
      item.goToAndStop(initialFrame, true);
      lastPlayedStepRef.current = stepRef.current;
      animRef.current = item;
      setLottieReady(true);

      if (!isStepped) {
        // Pause cleanly on frame 0 whenever an unhovered settle completes.
        let settling = false;
        item.addEventListener("enterFrame", () => {
          if (!item || activeRef.current || settling || item.isPaused) return;
          const f = item.currentFrame;
          if (item.playDirection < 0 && f <= 1.2) {
            settling = true;
            item.goToAndStop(0, true);
            settling = false;
          } else if (item.playDirection > 0 && f >= item.totalFrames - 1.5) {
            settling = true;
            item.goToAndStop(0, true);
            settling = false;
          }
        });

        if (activeRef.current) {
          item.setDirection(1);
          item.setSpeed(playSpeed);
          item.play();
        }
      }
    };

    if (cachedMorphData) {
      mountAnimation(cachedMorphData);
    } else {
      void loadMorphData().then(mountAnimation);
    }

    return () => {
      cancelled = true;
      animRef.current = null;
      item?.destroy();
    };
  }, [animate, playSpeed, isStepped]);

  useEffect(() => {
    stepRef.current = halfCycleStep;
    const item = animRef.current;
    if (!item || !animate || halfCycleStep === undefined) return;
    if (lastPlayedStepRef.current === halfCycleStep) return;
    lastPlayedStepRef.current = halfCycleStep;
    const total = fullFramesRef.current;
    // Play only the active morph windows of logo-morph.json (skipping static hold
    // frames) so the emblem morphs crisply the instant the user changes steps.
    const firstStart = Math.round(total * 0.075);
    const firstEnd = Math.round(total * 0.36);
    const secondStart = Math.round(total * 0.55);
    const secondEnd = Math.min(total - 1, Math.round(total * 0.84));
    item.setDirection(1);
    item.setSpeed(playSpeed);
    if (Math.abs(halfCycleStep) % 2 === 1) {
      item.playSegments([firstStart, firstEnd], true);
    } else {
      item.playSegments([secondStart, secondEnd], true);
    }
  }, [halfCycleStep, animate, playSpeed]);

  useEffect(() => {
    if (isStepped) return;
    const item = animRef.current;
    if (!item || !animate) return;
    if (active) {
      item.setDirection(1);
      item.setSpeed(playSpeed);
      item.play();
      return;
    }
    // Glide smoothly back to resting frame 0 along the shorter direction.
    const f = item.currentFrame;
    if (f <= 1 || f >= item.totalFrames - 1) {
      item.goToAndStop(0, true);
    } else if (f < item.totalFrames * 0.5) {
      item.setDirection(-1);
      item.setSpeed(1.25);
      item.play();
    } else {
      item.setDirection(1);
      item.setSpeed(1.25);
      item.play();
    }
  }, [active, animate, playSpeed, isStepped]);

  // While actively loading before Lottie mounts, show the preloaded animated
  // WebP so frame 1 is never blank; in interactive mode show static SVG at rest.
  const showWebpFallback = isLoader && active && animate && !lottieReady;
  const showStaticFallback = !animate || (!lottieReady && !active);

  return (
    <span
      className={className}
      style={{
        position: "relative",
        display: "grid",
        placeItems: "center",
        ...(className ? {} : { width: "100%", height: "100%" }),
      }}
      aria-hidden="true"
    >
      {(showWebpFallback || showStaticFallback) && (
        <img
          src={asset(showWebpFallback ? "logo-morph.webp" : "logo.svg")}
          alt=""
          decoding="async"
          style={{
            gridArea: "1 / 1",
            width: "100%",
            height: "100%",
            objectFit: "contain",
          }}
        />
      )}
      <span
        ref={hostRef}
        style={{
          position: "absolute",
          inset: 0,
          display: "grid",
          placeItems: "center",
          opacity: lottieReady && animate ? 1 : 0,
          transition: "opacity 140ms ease",
        }}
      />
    </span>
  );
}
