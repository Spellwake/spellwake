import { useEffect, useRef, useState, type ReactElement } from "react";
import lottie, { type AnimationItem } from "lottie-web/build/player/lottie_svg";
import { useAllowsControlMotion } from "@spellwake/ui";

const asset = (path: string): string =>
  `${import.meta.env.BASE_URL}${path}?v=sweep-full`;

const animations = new Map<string, Promise<unknown>>();

function loadMorphData(stepped: boolean): Promise<unknown> {
  const url = asset(stepped ? "logo-step.json" : "logo-morph.json");
  const cached = animations.get(url);
  if (cached) return cached;
  const request = fetch(url)
    .then((response) => {
      if (!response.ok)
        throw new Error(`Logo request failed (${response.status})`);
      return response.json();
    })
    .catch((error: unknown) => {
      animations.delete(url);
      console.warn("Unable to load the Spellwake animation", error);
      return null;
    });
  animations.set(url, request);
  return request;
}

let cachedWebmAlphaSupport: boolean | null = null;

/**
 * Chromium, Edge, WebView2, and Firefox decode VP9 WebM with full alpha on the
 * compositor/media thread (immune to JS main-thread stalls). Safari / iOS
 * WKWebView reports VP9 support but drops the alpha plane to opaque black, so
 * WebKit falls back to the animated WebP.
 */
function supportsTransparentWebm(): boolean {
  if (cachedWebmAlphaSupport !== null) return cachedWebmAlphaSupport;
  if (typeof document === "undefined" || typeof navigator === "undefined") {
    return false;
  }
  const ua = navigator.userAgent;
  const isSafariWebKit =
    /AppleWebKit/i.test(ua) &&
    !/Chrome|Chromium|Edg|OPR|Firefox|FxiOS|CriOS/i.test(ua);
  if (isSafariWebKit) {
    cachedWebmAlphaSupport = false;
    return false;
  }
  const probe = document.createElement("video");
  cachedWebmAlphaSupport = Boolean(
    probe.canPlayType?.('video/webm; codecs="vp9"'),
  );
  return cachedWebmAlphaSupport;
}

let preloadedVideoBlobUrl: string | null = null;
let preloadVideoPromise: Promise<string | null> | null = null;

/**
 * Preload `logo-morph.webm` once into an in-memory Blob URL so every loader
 * mount starts playback immediately without a network round-trip.
 */
function ensureLoaderVideoBlobUrl(): Promise<string | null> {
  if (preloadedVideoBlobUrl) return Promise.resolve(preloadedVideoBlobUrl);
  if (preloadVideoPromise) return preloadVideoPromise;
  if (typeof window === "undefined" || typeof URL === "undefined") {
    return Promise.resolve(null);
  }
  preloadVideoPromise = fetch(asset("logo-morph.webm"))
    .then((response) => {
      if (!response.ok) throw new Error(`Logo video failed (${response.status})`);
      return response.arrayBuffer();
    })
    .then((buffer) => {
      preloadedVideoBlobUrl = URL.createObjectURL(
        new Blob([buffer], { type: "video/webm" }),
      );
      return preloadedVideoBlobUrl;
    })
    .catch((error: unknown) => {
      preloadVideoPromise = null;
      console.warn("Unable to preload Spellwake loader video", error);
      return null;
    });
  return preloadVideoPromise;
}

if (typeof window !== "undefined") {
  if (supportsTransparentWebm()) {
    void ensureLoaderVideoBlobUrl();
  } else {
    const preload = new Image();
    preload.src = asset("logo-morph.webp");
  }
}

// The four-second Lottie source and the 60fps loader video both play in 2.4 seconds.
const PLAYBACK_SPEED = 5 / 3;

/**
 * The approved Spellwake gold emblem.
 * - `mode="loader"` (non-stepped): plays the hardware/compositor-decoded
 *   looping `logo-morph.webm` video (VP9 + alpha) so loaders never freeze when
 *   the JS main thread is busy compiling shaders, parsing chunks, or indexing
 *   cards. Falls back to `logo-morph.webp` on Safari/WebKit or if video fails.
 * - `mode="interactive"` (default) & `halfCycleStep`: uses the Lottie vector
 *   morph so hovering in the nav header plays forward and glides smoothly back
 *   to frame 0 on exit, and onboarding flips crisply by half-cycles.
 */
export function SpellwakeLogo({
  active = false,
  mode = "interactive",
  halfCycleStep,
  className,
}: {
  /** Runs the continuous original-to-mirror morph animation while true. */
  active?: boolean;
  /** `"loader"` plays off-main-thread looping video; `"interactive"` uses hover-driven Lottie. */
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
  const isContinuousLoader = isLoader && !isStepped;
  const hostRef = useRef<HTMLSpanElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const animRef = useRef<AnimationItem | null>(null);
  // lottie-web's playSegments() mutates item.totalFrames to the segment length,
  // so capture the true full frame count once on mount.
  const fullFramesRef = useRef<number>(240);
  const activeRef = useRef(active);
  activeRef.current = active;
  const stepRef = useRef(halfCycleStep);
  const lastPlayedStepRef = useRef<number | undefined>(halfCycleStep);
  const [lottieReady, setLottieReady] = useState(false);
  const [videoSrc, setVideoSrc] = useState<string>(
    () => preloadedVideoBlobUrl ?? asset("logo-morph.webm"),
  );
  const [videoReady, setVideoReady] = useState(false);
  const [videoFailed, setVideoFailed] = useState(false);

  const useVideoLoader =
    isContinuousLoader && animate && !videoFailed && supportsTransparentWebm();

  useEffect(() => {
    if (!useVideoLoader) return;
    void ensureLoaderVideoBlobUrl();
  }, [useVideoLoader]);

  useEffect(() => {
    if (!useVideoLoader) return;
    const video = videoRef.current;
    if (!video) return;
    video.muted = true;
    video.defaultMuted = true;
    if (active) {
      void video.play().catch(() => undefined);
    } else {
      video.pause();
    }
  }, [useVideoLoader, active, videoSrc]);

  useEffect(() => {
    if (!animate || isContinuousLoader) return;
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
        // Lottie mutates precompositions while resolving the two ribbon passes.
        animationData: structuredClone(animationData),
        rendererSettings: {
          preserveAspectRatio: "xMidYMid meet",
        },
      });
      item.setSpeed(PLAYBACK_SPEED);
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
        // End a settle exactly at rest, even when a slow frame skips the loop boundary.
        item.addEventListener("complete", () => {
          if (!activeRef.current) item?.goToAndStop(0, true);
        });

        if (activeRef.current) {
          item.setDirection(1);
          item.play();
        }
      }
    };

    void loadMorphData(isStepped).then(mountAnimation);

    return () => {
      cancelled = true;
      animRef.current = null;
      setLottieReady(false);
      item?.destroy();
    };
  }, [animate, isStepped, isContinuousLoader]);

  useEffect(() => {
    stepRef.current = halfCycleStep;
    const item = animRef.current;
    if (!item || !animate || halfCycleStep === undefined) return;
    if (lastPlayedStepRef.current === halfCycleStep) return;
    lastPlayedStepRef.current = halfCycleStep;
    const total = fullFramesRef.current;
    // Play only the active morph windows of logo-step.json (skipping static hold
    // frames) so the emblem morphs crisply the instant the user changes steps.
    const firstStart = Math.round(total * 0.075);
    const firstEnd = Math.round(total * 0.36);
    const secondStart = Math.round(total * 0.55);
    const secondEnd = Math.min(total - 1, Math.round(total * 0.84));
    item.setDirection(1);
    if (Math.abs(halfCycleStep) % 2 === 1) {
      item.playSegments([firstStart, firstEnd], true);
    } else {
      item.playSegments([secondStart, secondEnd], true);
    }
  }, [halfCycleStep, animate]);

  useEffect(() => {
    if (isStepped || isContinuousLoader) return;
    const item = animRef.current;
    if (!item || !animate) return;
    item.setLoop(active);
    if (active) {
      item.setDirection(1);
      item.play();
      return;
    }
    // Glide smoothly back to resting frame 0 along the shorter direction.
    const f = item.currentFrame;
    if (f <= 1 || f >= item.totalFrames - 1) {
      item.goToAndStop(0, true);
    } else {
      item.setDirection(f < item.totalFrames * 0.5 ? -1 : 1);
      item.play();
    }
  }, [active, animate, isStepped, isContinuousLoader]);

  if (isContinuousLoader) {
    const showVideo = useVideoLoader && active;
    const showWebpFallback = animate && active && !useVideoLoader;
    const showStaticMark = !showWebpFallback && (!showVideo || !videoReady);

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
        {(showStaticMark || showWebpFallback) && (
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
        {useVideoLoader && (
          <video
            ref={videoRef}
            src={videoSrc}
            autoPlay={active}
            loop
            muted
            playsInline
            preload="auto"
            disablePictureInPicture
            onLoadedData={(event) => {
              setVideoReady(true);
              if (active) {
                event.currentTarget.muted = true;
                void event.currentTarget.play().catch(() => undefined);
              }
            }}
            onPlaying={() => setVideoReady(true)}
            onError={() => {
              const directUrl = asset("logo-morph.webm");
              if (videoSrc !== directUrl) {
                setVideoSrc(directUrl);
              } else {
                setVideoFailed(true);
              }
            }}
            style={{
              position: "absolute",
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "contain",
              opacity: active && videoReady ? 1 : 0,
              pointerEvents: "none",
              transform: "translateZ(0)",
              willChange: "transform",
            }}
          />
        )}
      </span>
    );
  }

  const showFallback = !animate || !lottieReady;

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
      {showFallback && (
        <img
          src={asset("logo.svg")}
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
        }}
      />
    </span>
  );
}
