import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
} from "react";
import * as THREE from "three";
import {
  renderModel3DStill,
  renderModel3DStillBitmap,
} from "./render-still";
import {
  autoFrameCamera,
  createStudioLights,
  heroWebGLStage,
  sharedWebGLStudio,
  type HeroWebGLClaim,
} from "./studio";
import type {
  Model3DSubject,
  Model3DSubjectFactory,
  Stage3DCameraSpec,
  StudioLightingPreset,
} from "./types";

export type Model3DProps = {
  /** Factory creating the 3D subject (geometry, materials, optional per-frame update). */
  readonly createSubject: Model3DSubjectFactory;
  /** Stable key identifying the subject configuration (used for still caching & rebuilds). */
  readonly subjectKey: string;
  /** Studio PMREM environment and light rig preset. Defaults to `"studio"`. */
  readonly lighting?: StudioLightingPreset;
  /** Tone mapping exposure override. */
  readonly exposure?: number;
  /** Optional explicit camera spec; defaults to automatic bounding-box framing. */
  readonly camera?: Stage3DCameraSpec;
  /** Enable cursor-reactive hover tilt & live PBR/foil wake-up. Defaults to `true`. */
  readonly hoverTilt?: boolean;
  /** Maximum hover yaw tilt in radians. Defaults to `0.26` (~15 deg). */
  readonly maxTiltY?: number;
  /** Maximum hover pitch tilt in radians. Defaults to `0.18` (~10 deg). */
  readonly maxTiltX?: number;
  /** Enable interactive pointer-drag orbit rotation. Defaults to `false`. */
  readonly orbit?: boolean;
  /** Keep a subject with its own animation and input running without camera orbit. */
  readonly continuous?: boolean;
  /** Enable wheel zoom (multiplier around base camera distance). Defaults to `false`. */
  readonly zoom?: boolean;
  /** Minimum zoom distance multiplier when `zoom` is enabled. Defaults to `0.65`. */
  readonly minZoom?: number;
  /** Maximum zoom distance multiplier when `zoom` is enabled. Defaults to `2.2`. */
  readonly maxZoom?: number;
  /** Gentle idle showcase rotation (respects `prefers-reduced-motion`). Defaults to `false`. */
  readonly autoRotate?: boolean;
  /** Width of the offscreen still snapshot in CSS pixels. Defaults to `220`. */
  readonly stillWidth?: number;
  /** Height of the offscreen still snapshot in CSS pixels. Defaults to `220`. */
  readonly stillHeight?: number;
  readonly className?: string;
  readonly style?: CSSProperties;
  readonly ariaLabel?: string;
  readonly fallback?: ReactNode;
  readonly onReady?: () => void;
};

/**
 * Unified 3D model component backed by the single `sharedWebGLStudio` renderer.
 *
 * - At rest (tiles / thumbnails): paints a frame-budgeted cached still with 0 ongoing GPU cost.
 * - On hover (`hoverTilt` is true by default): wakes up on the shared WebGL context to smoothly
 *   tilt and update live PBR/foil/glint shaders, then settles back to sleep on mouse leave.
 * - With `orbit` / `zoom` / `autoRotate`: runs a full interactive inspection stage on the exact
 *   same shared WebGL context.
 */
export function Model3D({
  createSubject,
  subjectKey,
  lighting = "studio",
  exposure,
  camera: cameraSpec,
  hoverTilt = true,
  maxTiltY = 0.26,
  maxTiltX = 0.18,
  orbit = false,
  continuous = false,
  zoom = false,
  autoRotate = false,
  minZoom = 0.65,
  maxZoom = 2.2,
  stillWidth = 220,
  stillHeight = 220,
  className,
  style,
  ariaLabel,
  fallback = null,
  onReady,
}: Model3DProps): ReactElement {
  const entryId = useId();
  const hostRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const createSubjectRef = useRef(createSubject);
  createSubjectRef.current = createSubject;
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;

  const [failed, setFailed] = useState(false);

  const isContinuous = continuous || orbit || autoRotate;
  const stillCacheKey = `${subjectKey}:${lighting}:${stillWidth}x${stillHeight}`;

  // Mutable interaction state read by the shared studio RAF loop without React re-renders.
  const stateRef = useRef({
    hovered: false,
    dragging: false,
    lastClientX: 0,
    lastClientY: 0,
    pointerX: 0,
    pointerY: 0,
    rotX: 0,
    rotY: 0,
    targetRotX: 0,
    targetRotY: 0,
    zoomScale: 1,
    targetZoomScale: 1,
    settling: false,
    startedAtMs: 0,
    baseCamPos: new THREE.Vector3(0, 0, 5),
    baseLookAt: new THREE.Vector3(0, 0, 0),
    cssWidth: stillWidth,
    cssHeight: stillHeight,
    liveReady: false,
    needsLiveBuild: false,
  });

  useEffect(() => {
    const host = hostRef.current;
    const fallbackCanvas = canvasRef.current;
    const heroClaim: HeroWebGLClaim | null =
      isContinuous && host ? heroWebGLStage.claim(host) : null;
    const canvas = heroClaim ? heroClaim.canvas : fallbackCanvas;
    if (!canvas) return;
    setFailed(false);

    let cancelled = false;
    let subject: Model3DSubject | null = null;
    let scene: THREE.Scene | null = null;
    let pivot: THREE.Group | null = null;
    let camera: THREE.PerspectiveCamera | null = null;
    let buildingLive = false;
    let heroRafId: number | null = null;
    let heroLastMs = performance.now();

    const st = stateRef.current;
    st.rotX = 0;
    st.rotY = 0;
    st.targetRotX = 0;
    st.targetRotY = 0;
    st.zoomScale = 1;
    st.targetZoomScale = 1;
    st.settling = false;
    st.liveReady = false;
    st.startedAtMs = performance.now();

    const reducedMotion =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

    const measureCanvas = (): void => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        st.cssWidth = rect.width;
        st.cssHeight = rect.height;
      }
    };
    measureCanvas();

    const paintStillBitmap = (bitmap: ImageBitmap): void => {
      if (
        cancelled ||
        st.hovered ||
        st.dragging ||
        bitmap.width === 0 ||
        bitmap.height === 0
      ) {
        return;
      }
      measureCanvas();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      const w = Math.max(1, Math.round(st.cssWidth * dpr));
      const h = Math.max(1, Math.round(st.cssHeight * dpr));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
      }
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.clearRect(0, 0, w, h);
      ctx.drawImage(bitmap, 0, 0, w, h);
      onReadyRef.current?.();
    };

    const paintStillUrl = (url: string): void => {
      const img = new Image();
      img.onload = () => {
        if (cancelled || st.hovered || st.dragging) return;
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        const w = Math.max(1, Math.round(st.cssWidth * dpr));
        const h = Math.max(1, Math.round(st.cssHeight * dpr));
        if (canvas.width !== w || canvas.height !== h) {
          canvas.width = w;
          canvas.height = h;
        }
        const ctx = canvas.getContext("2d");
        if (!ctx) return;
        ctx.clearRect(0, 0, w, h);
        ctx.drawImage(img, 0, 0, w, h);
        onReadyRef.current?.();
      };
      img.src = url;
    };

    const ensureLiveScene = async (): Promise<void> => {
      if (cancelled || subject || buildingLive) return;
      const renderer = heroClaim
        ? heroClaim.renderer
        : sharedWebGLStudio.getRenderer();
      if (!renderer) {
        setFailed(true);
        return;
      }
      buildingLive = true;
      let built: Model3DSubject | null = null;
      try {
        built = await createSubjectRef.current(renderer);
        if (cancelled) {
          built.dispose();
          built = null;
          return;
        }
        const nextScene = new THREE.Scene();
        const env = heroClaim
          ? heroClaim.getEnvironment(lighting)
          : sharedWebGLStudio.getEnvironment(lighting);
        if (env) nextScene.environment = env;
        const lights = built.lights ?? createStudioLights(lighting);
        for (const light of lights) nextScene.add(light);

        const nextPivot = new THREE.Group();
        nextPivot.add(built.object);
        nextScene.add(nextPivot);

        const nextCamera = new THREE.PerspectiveCamera(
          cameraSpec?.fov ?? 34,
          st.cssWidth / Math.max(st.cssHeight, 1),
          cameraSpec?.near ?? 0.1,
          cameraSpec?.far ?? 80,
        );
        if (built.configureCamera) {
          built.configureCamera(nextCamera, st.cssWidth, st.cssHeight);
        } else {
          autoFrameCamera(nextCamera, built.object, cameraSpec);
        }
        if (typeof renderer.compileAsync === "function") {
          await renderer.compileAsync(nextScene, nextCamera);
          if (cancelled) {
            built.dispose();
            built = null;
            return;
          }
        }
        subject = built;
        built = null;
        scene = nextScene;
        pivot = nextPivot;
        camera = nextCamera;
        st.baseCamPos.copy(nextCamera.position);
        st.baseLookAt.set(...(cameraSpec?.lookAt ?? [0, 0, 0]));
        st.liveReady = true;
        wakeLive();
        onReadyRef.current?.();
      } catch {
        built?.dispose();
        if (!cancelled) setFailed(true);
      } finally {
        buildingLive = false;
      }
    };

    // 1. For non-continuous tiles, paint a cached still first (0 ongoing GPU cost).
    // Prefer GPU-backed ImageBitmaps (zero synchronous toDataURL/PNG encode stalls),
    // and defer uncached stills until the tile is near the viewport.
    const stillAbort = new AbortController();
    let visibilityObserver: IntersectionObserver | null = null;
    if (!isContinuous) {
      const supportsBitmap = typeof createImageBitmap === "function";
      const cachedBitmap = supportsBitmap
        ? sharedWebGLStudio.getCachedStillBitmap(stillCacheKey)
        : null;
      const cachedUrl = !cachedBitmap
        ? sharedWebGLStudio.getCachedStill(stillCacheKey)
        : null;
      if (cachedBitmap) {
        paintStillBitmap(cachedBitmap);
      } else if (cachedUrl) {
        paintStillUrl(cachedUrl);
      } else {
        let stillRequested = false;
        const requestStill = (prioritize: boolean): void => {
          if (cancelled || stillRequested) return;
          stillRequested = true;
          const opts = {
            width: stillWidth,
            height: stillHeight,
            cacheKey: stillCacheKey,
            lighting,
            ...(exposure !== undefined ? { exposure } : {}),
            ...(cameraSpec !== undefined ? { camera: cameraSpec } : {}),
            prioritize,
            signal: stillAbort.signal,
          };
          if (supportsBitmap) {
            void renderModel3DStillBitmap(createSubjectRef.current, opts).then(
              (bitmap) => {
                if (cancelled) return;
                if (bitmap) {
                  paintStillBitmap(bitmap);
                } else {
                  setFailed(true);
                }
              },
            );
          } else {
            void renderModel3DStill(createSubjectRef.current, opts).then(
              (url) => {
                if (cancelled) return;
                if (url) {
                  paintStillUrl(url);
                } else {
                  setFailed(true);
                }
              },
            );
          }
        };

        const rect = canvas.getBoundingClientRect();
        const vh = typeof window !== "undefined" ? window.innerHeight : 900;
        const nearViewport =
          rect.width > 0 && rect.bottom >= -480 && rect.top <= vh + 480;

        if (nearViewport || typeof IntersectionObserver === "undefined") {
          requestStill(rect.width > 0 && rect.bottom >= 0 && rect.top <= vh);
        } else {
          visibilityObserver = new IntersectionObserver(
            (entries) => {
              if (entries.some((entry) => entry.isIntersecting)) {
                visibilityObserver?.disconnect();
                visibilityObserver = null;
                requestStill(true);
              }
            },
            { rootMargin: "480px 0px" },
          );
          visibilityObserver.observe(canvas);
        }
      }
    } else {
      void ensureLiveScene();
    }

    // 2. Render directly on `heroWebGLStage` when claimed (zero 2D blit),
    // otherwise register with the single shared WebGL studio loop.
    const liveId = `${entryId}:${subjectKey}`;
    const isFrameActive = (): boolean => {
      if (cancelled) return false;
      if (typeof document !== "undefined" && document.hidden) return false;
      if (st.needsLiveBuild && !subject && !buildingLive) {
        st.needsLiveBuild = false;
        void ensureLiveScene();
      }
      if (!st.liveReady || !scene || !camera || !pivot) return false;
      if (isContinuous) return true;
      return st.hovered || st.dragging || st.settling;
    };

    const renderFrame = (nowMs: number, dtSec: number): void => {
      if (!scene || !camera || !pivot || !subject) return;
      const elapsedSec = (nowMs - st.startedAtMs) / 1000;

      if (!orbit) {
        st.targetRotY = st.hovered && hoverTilt ? st.pointerX * maxTiltY : 0;
        st.targetRotX = st.hovered && hoverTilt ? -st.pointerY * maxTiltX : 0;
      } else if (autoRotate && !st.dragging && !reducedMotion) {
        st.targetRotY += dtSec * 0.32;
      }

      const damp = 1 - Math.exp(-10 * dtSec);
      st.rotX += (st.targetRotX - st.rotX) * damp;
      st.rotY += (st.targetRotY - st.rotY) * damp;
      st.zoomScale += (st.targetZoomScale - st.zoomScale) * damp;

      pivot.rotation.x = st.rotX;
      pivot.rotation.y = st.rotY;

      if (zoom) {
        const offset = st.baseCamPos.clone().sub(st.baseLookAt);
        camera.position
          .copy(st.baseLookAt)
          .addScaledVector(offset, st.zoomScale);
        camera.lookAt(st.baseLookAt);
      }

      subject.update?.(
        elapsedSec,
        {
          x: st.pointerX,
          y: st.pointerY,
          active: st.hovered || st.dragging,
        },
        dtSec,
      );

      if (heroClaim) {
        const heroDpr = Math.min(
          typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1,
          1.5,
        );
        heroClaim.render(
          scene,
          camera,
          st.cssWidth,
          st.cssHeight,
          heroDpr,
          exposure ?? subject.exposure ?? 1.08,
        );
      } else {
        const dpr = sharedWebGLStudio.previewDpr(st.dragging);
        sharedWebGLStudio.renderAndBlit(
          scene,
          camera,
          canvas,
          st.cssWidth,
          st.cssHeight,
          dpr,
          exposure ?? subject.exposure ?? 1.08,
        );
      }

      if (
        !isContinuous &&
        !st.hovered &&
        !st.dragging &&
        Math.abs(st.rotX) < 0.0015 &&
        Math.abs(st.rotY) < 0.0015
      ) {
        st.rotX = 0;
        st.rotY = 0;
        st.settling = false;
      }
    };

    const tickHero = (nowMs: number): void => {
      heroRafId = null;
      if (cancelled || !heroClaim) return;
      const dtSec = Math.min(Math.max((nowMs - heroLastMs) / 1000, 0.001), 0.1);
      heroLastMs = nowMs;
      if (!isFrameActive()) return;
      renderFrame(nowMs, dtSec);
      if (isFrameActive()) {
        heroRafId = window.requestAnimationFrame(tickHero);
      }
    };

    const wakeLive = (): void => {
      if (heroClaim) {
        if (!cancelled && heroRafId === null) {
          heroLastMs = performance.now();
          heroRafId = window.requestAnimationFrame(tickHero);
        }
      } else {
        sharedWebGLStudio.wake();
      }
    };

    const onVisibility = (): void => {
      if (!document.hidden && isFrameActive()) wakeLive();
    };
    if (heroClaim && typeof document !== "undefined") {
      document.addEventListener("visibilitychange", onVisibility);
    }

    const unregister = heroClaim
      ? () => {
          if (heroRafId !== null) {
            window.cancelAnimationFrame(heroRafId);
            heroRafId = null;
          }
          if (typeof document !== "undefined") {
            document.removeEventListener("visibilitychange", onVisibility);
          }
        }
      : sharedWebGLStudio.registerLive({
          id: liveId,
          isActive: isFrameActive,
          render: (_renderer, nowMs, dtSec) => renderFrame(nowMs, dtSec),
        });

    // 3. Pointer & resize listeners.
    const onPointerEnter = (): void => {
      if (!hoverTilt && !orbit) return;
      st.hovered = true;
      st.settling = false;
      if (!subject && !buildingLive) {
        st.needsLiveBuild = true;
        void ensureLiveScene();
      }
      wakeLive();
    };

    const onPointerMove = (e: PointerEvent): void => {
      const rect = canvas.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        st.pointerX = ((e.clientX - rect.left) / rect.width) * 2 - 1;
        st.pointerY = -(((e.clientY - rect.top) / rect.height) * 2 - 1);
      }
      if (orbit && st.dragging) {
        const dx = e.clientX - st.lastClientX;
        const dy = e.clientY - st.lastClientY;
        st.lastClientX = e.clientX;
        st.lastClientY = e.clientY;
        st.targetRotY += dx * 0.009;
        st.targetRotX = Math.max(
          -1.15,
          Math.min(1.15, st.targetRotX + dy * 0.009),
        );
      }
      if (st.hovered || st.dragging) wakeLive();
    };

    const onPointerLeave = (): void => {
      st.hovered = false;
      st.pointerX = 0;
      st.pointerY = 0;
      if (!isContinuous && st.liveReady) {
        st.settling = true;
        wakeLive();
      }
    };

    const onPointerDown = (e: PointerEvent): void => {
      if (!orbit || !e.isPrimary || e.button !== 0) return;
      st.dragging = true;
      sharedWebGLStudio.setInteracting(liveId, true);
      st.lastClientX = e.clientX;
      st.lastClientY = e.clientY;
      try {
        canvas.setPointerCapture(e.pointerId);
      } catch {
        // Ignore capture failures on synthetic events.
      }
      wakeLive();
    };

    const onPointerUp = (e: PointerEvent): void => {
      if (!st.dragging) return;
      st.dragging = false;
      sharedWebGLStudio.setInteracting(liveId, false);
      try {
        canvas.releasePointerCapture(e.pointerId);
      } catch {
        // Ignore release failures.
      }
    };

    const onWheel = (e: WheelEvent): void => {
      if (!zoom) return;
      e.preventDefault();
      st.targetZoomScale = Math.max(
        minZoom,
        Math.min(maxZoom, st.targetZoomScale * (1 + e.deltaY * 0.0012)),
      );
      wakeLive();
    };

    canvas.addEventListener("pointerenter", onPointerEnter);
    canvas.addEventListener("pointermove", onPointerMove);
    canvas.addEventListener("pointerleave", onPointerLeave);
    canvas.addEventListener("pointerdown", onPointerDown);
    canvas.addEventListener("pointerup", onPointerUp);
    canvas.addEventListener("pointercancel", onPointerUp);
    if (zoom) canvas.addEventListener("wheel", onWheel, { passive: false });

    const ro =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            measureCanvas();
            if (st.liveReady) wakeLive();
          })
        : null;
    ro?.observe(canvas);

    return () => {
      cancelled = true;
      visibilityObserver?.disconnect();
      visibilityObserver = null;
      stillAbort.abort();
      sharedWebGLStudio.setInteracting(liveId, false);
      unregister();
      ro?.disconnect();
      canvas.removeEventListener("pointerenter", onPointerEnter);
      canvas.removeEventListener("pointermove", onPointerMove);
      canvas.removeEventListener("pointerleave", onPointerLeave);
      canvas.removeEventListener("pointerdown", onPointerDown);
      canvas.removeEventListener("pointerup", onPointerUp);
      canvas.removeEventListener("pointercancel", onPointerUp);
      if (zoom) canvas.removeEventListener("wheel", onWheel);
      subject?.dispose();
      heroClaim?.release();
    };
  }, [
    entryId,
    subjectKey,
    lighting,
    exposure,
    cameraSpec,
    hoverTilt,
    maxTiltY,
    maxTiltX,
    orbit,
    zoom,
    autoRotate,
    minZoom,
    maxZoom,
    isContinuous,
    stillWidth,
    stillHeight,
    stillCacheKey,
  ]);

  if (failed && fallback !== null) {
    return <>{fallback}</>;
  }

  if (isContinuous) {
    return (
      <div
        ref={hostRef}
        className={className}
        style={{
          display: "block",
          width: "100%",
          height: "100%",
          touchAction: orbit ? "none" : undefined,
          ...style,
        }}
        aria-label={ariaLabel}
        aria-hidden={ariaLabel ? undefined : true}
      >
        <canvas
          ref={canvasRef}
          style={{
            display: "block",
            width: "100%",
            height: "100%",
            touchAction: orbit ? "none" : undefined,
          }}
        />
      </div>
    );
  }

  return (
    <canvas
      ref={canvasRef}
      className={className}
      style={{
        display: "block",
        width: "100%",
        height: "100%",
        touchAction: orbit ? "none" : undefined,
        ...style,
      }}
      aria-label={ariaLabel}
      aria-hidden={ariaLabel ? undefined : true}
    />
  );
}
