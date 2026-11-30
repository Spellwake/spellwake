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

/**
 * The approved Spellwake gold emblem.
 * - `mode="loader"`: plays the pre-rendered animated WebP (`logo-morph.webp`)
 *   baked directly from `logo-morph.json`, so decoding runs off the JavaScript
 *   main thread and never freezes during heavy 3D room / WebGL loading.
 * - `mode="interactive"` (default): uses the Lottie vector morph so hovering
 *   in the nav header plays forward and glides smoothly back to frame 0 on exit.
 */
export function SpellwakeLogo({
  active = false,
  mode = "interactive",
  className,
}: {
  /** Runs the continuous original-to-mirror morph animation while true. */
  active?: boolean;
  /** `"loader"` uses the off-main-thread animated WebP; `"interactive"` uses hover-driven Lottie. */
  mode?: "interactive" | "loader";
  className?: string;
}): ReactElement {
  const animate = useAllowsControlMotion();
  const useWebpLoader = mode === "loader" && active && animate;
  const hostRef = useRef<HTMLSpanElement>(null);
  const animRef = useRef<AnimationItem | null>(null);
  const activeRef = useRef(active);
  activeRef.current = active;
  const [lottieReady, setLottieReady] = useState(false);

  useEffect(() => {
    if (!animate || mode === "loader") return;
    const container = hostRef.current;
    if (!container) return;
    let cancelled = false;
    let item: AnimationItem | null = null;

    const mountAnimation = (animationData: unknown) => {
      if (cancelled || !animationData || !hostRef.current) return;
      item = lottie.loadAnimation({
        container: hostRef.current,
        renderer: "svg",
        loop: true,
        autoplay: false,
        animationData,
        rendererSettings: {
          preserveAspectRatio: "xMidYMid meet",
        },
      });
      item.goToAndStop(0, true);
      animRef.current = item;
      setLottieReady(true);

      // Pause cleanly on frame 0 whenever an unhovered settle completes.
      item.addEventListener("enterFrame", () => {
        if (!item || activeRef.current) return;
        const f = item.currentFrame;
        if (item.playDirection < 0 && f <= 1.2) {
          item.goToAndStop(0, true);
        } else if (item.playDirection > 0 && f >= item.totalFrames - 1.5) {
          item.goToAndStop(0, true);
        }
      });

      if (activeRef.current) {
        item.setDirection(1);
        item.setSpeed(1.15);
        item.play();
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
  }, [animate, mode]);

  useEffect(() => {
    const item = animRef.current;
    if (!item || !animate || mode === "loader") return;
    if (active) {
      item.setDirection(1);
      item.setSpeed(1.15);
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
  }, [active, animate, mode]);

  if (mode === "loader") {
    return (
      <span
        className={className}
        style={{ position: "relative", display: "grid", placeItems: "center" }}
        aria-hidden="true"
      >
        <img
          src={asset(useWebpLoader ? "logo-morph.webp" : "logo.svg")}
          alt=""
          decoding="async"
          style={{ width: "100%", height: "100%", objectFit: "contain" }}
        />
      </span>
    );
  }

  // While actively animating, wait for the unified Lottie morph emblem rather
  // than flashing a separate static SVG that visibly swaps.
  const showStaticFallback = !animate || (!lottieReady && !active);

  return (
    <span
      className={className}
      style={{ position: "relative", display: "grid", placeItems: "center" }}
      aria-hidden="true"
    >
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
      {showStaticFallback && (
        <img
          src={asset("logo.svg")}
          alt=""
          style={{ width: "100%", height: "100%", objectFit: "contain" }}
        />
      )}
    </span>
  );
}
