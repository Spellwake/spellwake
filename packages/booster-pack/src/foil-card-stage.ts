import { FOIL_FRAGMENT_SHADER } from "./foil-material";
import {
  recordFoilStageCreated,
  recordFoilStageDisposed,
} from "./foil-stage-diagnostics";
import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  CARD_H,
  FOIL_VERTEX_SHADER,
  acquireTablePrint,
  bakedCpuCache,
  bindCard,
  bindFinish,
  buildCardTextures,
  buildTexturesFromCpuMaps,
  createCardGeometry,
  createUniforms,
  frameIndex,
  loadFinish,
  type BakedCardMaps,
  type CardBorderColor,
  type FoilCardHandle,
  type FoilFinishId,
  type FoilMaps,
  type NeonInkColor,
  type OriginalFoilFrame,
  type PatternFoilKind,
  type TablePrint,
  type Uniforms,
} from "./table-foil-print";

export {
  acquireTablePrint,
  type CardBorderColor,
  type FoilCardHandle,
  type FoilFinishId,
  type NeonInkColor,
  type OriginalFoilFrame,
  type PatternFoilKind,
  type TablePrint,
};

export function mountFoilCardStage(
  host: HTMLElement,
  options: {
    url: string;
    finish: FoilFinishId;
    originalFrame?: OriginalFoilFrame;
    neonColor?: NeonInkColor;
    patternKind?: PatternFoilKind;
    borderColor?: CardBorderColor;
    squareCorners?: boolean;
    serialNumber?: string | null;
    canvasClassName?: string;
    /**
     * `"shimmer"` (default) keeps a gentle idle breathing sweep on hero foils;
     * `"hover-only"` sleeps at 0 FPS once settled and wakes on hover/tilt.
     */
    idleMotion?: "shimmer" | "hover-only";
    onReady?: () => void;
  },
): FoilCardHandle | null {
  const sharedRenderer = sharedWebGLStudio.getRenderer();
  if (!sharedRenderer) return null;

  recordFoilStageCreated();
  let disposed = false;
  let currentFinish: FoilFinishId = options.finish;
  let currentNeon: NeonInkColor = options.neonColor ?? "pink";
  let currentPattern: PatternFoilKind = options.patternKind ?? "mana_foil";
  const borderColor: CardBorderColor = options.borderColor ?? "black";
  let targetX = 0;
  let targetY = 0;
  let hovering = false;

  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  let curWidth = Math.max(180, host.clientWidth || 268);
  let curHeight = Math.max(
    180,
    host.clientHeight || Math.round((curWidth * 88) / 63),
  );
  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";
  if (options.canvasClassName) {
    displayCanvas.className = options.canvasClassName;
  }
  host.appendChild(displayCanvas);

  const scene = new THREE.Scene();
  const fovDeg = 28;
  const camera = new THREE.PerspectiveCamera(
    fovDeg,
    curWidth / curHeight,
    0.1,
    20,
  );
  // Analytic 1:1 framing with the 2D card frame underneath (`foilCanvasHost` has
  // `inset: -16%`, so the canvas is 1.32x the card box). Keeps 2D->3D handoff
  // pixel-exact with zero zoom pop while leaving full margin for +-16deg tilt.
  const canvasInsetScale = 1.32;
  const restCameraZ =
    (CARD_H * canvasInsetScale) / (2 * Math.tan((fovDeg * Math.PI) / 360));
  camera.position.set(0, 0, restCameraZ);

  const geometry = createCardGeometry(Boolean(options.squareCorners));
  const uniforms = createUniforms();
  uniforms.uOriginalFrame.value = frameIndex(options.originalFrame);
  const material = new THREE.ShaderMaterial({
    vertexShader: FOIL_VERTEX_SHADER,
    fragmentShader: FOIL_FRAGMENT_SHADER,
    uniforms,
    transparent: true,
  });
  const mesh = new THREE.Mesh(geometry, material);
  scene.add(mesh);

  let baked: BakedCardMaps | null = null;
  const reducedMotion = window.matchMedia(
    "(prefers-reduced-motion: reduce)",
  ).matches;
  const start = performance.now();
  let curX = 0;
  let curY = 0;
  let maps: FoilMaps | null = null;

  let settling = false;
  let lastRenderMs = start;
  const IDLE_FOIL_FRAME_INTERVAL_MS = 30;
  const passiveShimmer = (options.idleMotion ?? "shimmer") === "shimmer";

  const renderFrame = (now: number): void => {
    if (disposed || !baked || !compiled || !finishReady) return;
    const dtSec = Math.min(Math.max((now - lastRenderMs) * 0.001, 0.001), 0.1);
    lastRenderMs = now;
    const t = (now - start) * 0.001;
    const isNonfoil = !maps;
    const allowIdleOscillation = !reducedMotion && !isNonfoil && passiveShimmer;
    const idleX = allowIdleOscillation ? Math.sin(t * 0.85) * 0.14 : 0;
    const idleY = allowIdleOscillation ? Math.cos(t * 0.65) * 0.22 : 0;
    const desiredX = hovering ? targetX : idleX;
    const desiredY = hovering ? targetY : idleY;

    const damp = reducedMotion ? 0.5 : 1 - Math.exp(-7.5 * dtSec);

    curX += (desiredX - curX) * damp;
    curY += (desiredY - curY) * damp;

    if (
      !allowIdleOscillation &&
      !hovering &&
      Math.abs(desiredX - curX) < 0.0015 &&
      Math.abs(desiredY - curY) < 0.0015
    ) {
      curX = desiredX;
      curY = desiredY;

      settling = false;
    }
    mesh.rotation.x = curX * 0.22;
    mesh.rotation.y = curY * 0.28;
    uniforms.uTiltX.value = curX;
    uniforms.uTiltY.value = curY;
    const sweep = allowIdleOscillation
      ? curY * 1.2 + Math.sin(t * 0.7) * 0.35
      : curY * 1.2 + 0.2;
    uniforms.uLight1.value.set(
      Math.sin(sweep * 1.1) * 2.2 + 0.8,
      2.1 + curX * 1.2,
      2.8,
    );
    sharedWebGLStudio.renderAndBlit(
      scene,
      camera,
      displayCanvas,
      curWidth,
      curHeight,
      // Small opening-hand and fan cards scale up on hover. Preserve fine ink
      // and glints during that transform, bounded by the existing 2x ceiling.
      Math.min(2, Math.max(dpr, 512 / curWidth)),
      1.0,
    );
  };

  let hasNotifiedReady = false;
  let compiled = typeof sharedRenderer.compileAsync !== "function";
  let finishReady = false;

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: `foil-card:${Math.random().toString(36).slice(2)}`,
    isActive: () =>
      !disposed &&
      compiled &&
      finishReady &&
      hasNotifiedReady &&
      !reducedMotion &&
      ((passiveShimmer && maps !== null) || hovering || settling),
    render: (_renderer, now) => {
      if (maps && !hovering && now - lastRenderMs < IDLE_FOIL_FRAME_INTERVAL_MS)
        return;
      renderFrame(now);
    },
  });

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      if (disposed) return;
      const rect = entries[0]?.contentRect;
      if (!rect || rect.width < 16 || rect.height < 16) return;
      curWidth = Math.round(rect.width);
      curHeight = Math.round(rect.height);
      camera.aspect = curWidth / curHeight;
      camera.updateProjectionMatrix();
      if (baked && compiled) renderFrame(performance.now());
      if (!reducedMotion) sharedWebGLStudio.wake();
    });
    resizeObserver.observe(host);
  }

  // Wait for the scan, material and parallel shader compilation in any order.
  const present = () => {
    if (!baked || !compiled || !finishReady || disposed) return;
    settling = true;
    renderFrame(performance.now());
    if (!hasNotifiedReady) {
      hasNotifiedReady = true;
      options.onReady?.();
    }
    if (!reducedMotion) sharedWebGLStudio.wake();
  };
  if (!compiled) {
    const finishCompile = () => {
      compiled = true;
      present();
    };
    void sharedRenderer
      .compileAsync(scene, camera)
      .then(finishCompile, finishCompile);
  }

  let finishGen = 0;
  const updateFinish = async () => {
    const gen = ++finishGen;
    finishReady = false;
    maps?.release();
    maps = null;
    bindFinish(uniforms, null, currentFinish, currentNeon, currentPattern);
    let next: FoilMaps | null;
    try {
      next = await loadFinish(currentFinish, currentPattern);
    } catch (error) {
      if (!disposed && gen === finishGen) {
        // Never report a paper render as a finished foil or leave a previous
        // printing visible after switching finishes.
        displayCanvas.getContext("2d")?.clearRect(0, 0, displayCanvas.width, displayCanvas.height);
        console.error("Could not load foil", currentFinish, error);
      }
      return;
    }
    if (disposed || gen !== finishGen) {
      next?.release();
      return;
    }
    maps = next;
    bindFinish(uniforms, maps, currentFinish, currentNeon, currentPattern);
    finishReady = true;
    present();
  };

  let loadGen = 0;
  let activeImg: HTMLImageElement | null = null;
  let loadedUrl = "";

  const applyBakedMaps = (nextBaked: BakedCardMaps): void => {
    const prevBaked = baked;
    baked = nextBaked;
    bindCard(uniforms, baked, borderColor, options.serialNumber);
    prevBaked?.cardTex.dispose();
    prevBaked?.maskTex.dispose();
    prevBaked?.normalTex.dispose();
    present();
  };

  const clearBakedMaps = (): void => {
    const prevBaked = baked;
    baked = null;
    uniforms.uCardTex.value = null;
    uniforms.uMaskTex.value = null;
    uniforms.uNormalTex.value = null;
    prevBaked?.cardTex.dispose();
    prevBaked?.maskTex.dispose();
    prevBaked?.normalTex.dispose();
    const ctx2d = displayCanvas.getContext("2d");
    if (ctx2d) {
      ctx2d.clearRect(0, 0, displayCanvas.width, displayCanvas.height);
    }
  };

  const loadTextureUrl = (nextUrl: string): void => {
    if (disposed || !nextUrl || nextUrl === loadedUrl) return;
    const gen = ++loadGen;
    if (activeImg) {
      activeImg.onload = null;
      activeImg.onerror = null;
    }
    // Clear any prior card textures immediately so an in-flight or failed swap
    // never retains a stale face from the previous card.
    if (baked) {
      clearBakedMaps();
    }
    const cacheKey = `${nextUrl}|${borderColor}|${options.serialNumber ?? ""}`;
    const cached = bakedCpuCache.get(cacheKey);
    if (cached) {
      loadedUrl = nextUrl;
      bakedCpuCache.delete(cacheKey);
      bakedCpuCache.set(cacheKey, cached);
      applyBakedMaps(
        buildTexturesFromCpuMaps(
          cached,
          sharedRenderer.capabilities.getMaxAnisotropy(),
        ),
      );
      return;
    }
    const img = new Image();
    activeImg = img;
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => {
      if (disposed || gen !== loadGen) return;
      try {
        const nextBaked = buildCardTextures(
          img,
          sharedRenderer.capabilities.getMaxAnisotropy(),
          borderColor,
          options.serialNumber,
          cacheKey,
        );
        loadedUrl = nextUrl;
        applyBakedMaps(nextBaked);
      } catch (error) {
        loadedUrl = "";
        clearBakedMaps();
        console.error("Could not prepare foil textures", error);
      }
    };
    img.onerror = () => {
      if (disposed || gen !== loadGen) return;
      loadedUrl = "";
      clearBakedMaps();
    };
    img.src = nextUrl;
  };
  void updateFinish();
  loadTextureUrl(options.url);

  return {
    setUrl: (nextUrl: string) => {
      loadTextureUrl(nextUrl);
    },
    setFinish: (
      next: FoilFinishId,
      extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
    ) => {
      if (disposed) return;
      const neon = extra?.neonColor ?? currentNeon;
      const pattern = extra?.patternKind ?? currentPattern;
      if (
        next === currentFinish &&
        neon === currentNeon &&
        pattern === currentPattern
      )
        return;
      currentFinish = next;
      currentNeon = neon;
      currentPattern = pattern;
      void updateFinish();
    },
    setPointer: (x: number, y: number, isHovering: boolean) => {
      targetX = x;
      targetY = y;
      hovering = isHovering;
      settling = true;
      if (reducedMotion && baked && !disposed) {
        renderFrame(performance.now());
      } else {
        sharedWebGLStudio.wake();
      }
    },
    dispose: () => {
      if (disposed) return;
      disposed = true;
      recordFoilStageDisposed();
      unregisterLive();
      resizeObserver?.disconnect();
      resizeObserver = null;
      loadGen += 1;
      if (activeImg) {
        activeImg.onload = null;
        activeImg.onerror = null;
        activeImg.src = "";
        activeImg = null;
      }
      baked?.cardTex.dispose();
      baked?.maskTex.dispose();
      baked?.normalTex.dispose();
      maps?.release();
      maps = null;
      geometry.dispose();
      material.dispose();
      displayCanvas.remove();
    },
  };
}

export type FoilCardStillOptions = {
  /** Uncached, full-resolution studio PNG. */
  printSize?: boolean;
  url: string;
  finish: FoilFinishId;
  originalFrame?: OriginalFoilFrame;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  squareCorners?: boolean;
  serialNumber?: string | null;
};

type SharedStillRenderer = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  roundMesh: THREE.Mesh;
  squareMesh: THREE.Mesh;
  uniforms: Uniforms;
  compilePromise: Promise<void>;
  compiled: boolean;
};

const STILL_W = 315;
const STILL_H = 440;
const STILL_CACHE_MAX = 200;

let sharedStill: SharedStillRenderer | null = null;
let sharedStillFailed = false;
const stillCache = new Map<string, string>();
const stillInFlight = new Map<string, Promise<string | null>>();

sharedWebGLStudio.onContextRestored(() => {
  sharedStill = null;
  sharedStillFailed = false;
});

function getSharedStillRenderer(): SharedStillRenderer | null {
  if (sharedStill) return sharedStill;
  if (sharedStillFailed) return null;
  try {
    const renderer = sharedWebGLStudio.getRenderer();
    if (!renderer) {
      // Renderer may be transiently unavailable during context loss; do not permanently latch failure.
      return null;
    }

    const scene = new THREE.Scene();
    const fovDeg = 28;
    const camera = new THREE.PerspectiveCamera(
      fovDeg,
      STILL_W / STILL_H,
      0.1,
      20,
    );
    const cameraZ = CARD_H / (2 * Math.tan((fovDeg * Math.PI) / 360));
    camera.position.set(0, 0, cameraZ);

    const uniforms = createUniforms();
    uniforms.uTiltX.value = 0.2;
    uniforms.uTiltY.value = 0.24;

    const material = new THREE.ShaderMaterial({
      vertexShader: FOIL_VERTEX_SHADER,
      fragmentShader: FOIL_FRAGMENT_SHADER,
      uniforms,
      transparent: true,
    });
    const roundMesh = new THREE.Mesh(createCardGeometry(false), material);
    const squareMesh = new THREE.Mesh(createCardGeometry(true), material);
    squareMesh.visible = false;
    scene.add(roundMesh);
    scene.add(squareMesh);

    const state: SharedStillRenderer = {
      renderer,
      scene,
      camera,
      roundMesh,
      squareMesh,
      uniforms,
      compilePromise: Promise.resolve(),
      compiled: typeof renderer.compileAsync !== "function",
    };
    if (!state.compiled) {
      state.compilePromise = renderer.compileAsync(scene, camera).then(
        () => {
          state.compiled = true;
        },
        () => {
          state.compiled = true;
        },
      );
    }

    sharedStill = state;
    return sharedStill;
  } catch {
    sharedStillFailed = true;
    return null;
  }
}

function loadImageCors(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function stillCacheKey(options: FoilCardStillOptions): string {
  return [
    options.url,
    options.printSize ? "print" : "preview",
    options.finish,
    options.originalFrame ?? "",
    options.neonColor ?? "",
    options.patternKind ?? "",
    options.borderColor ?? "black",
    options.squareCorners ? "1" : "0",
    options.serialNumber ?? "",
  ].join("|");
}

/**
 * Renders a static grid-tile preview using the exact same WebGL2 18-treatment
 * GLSL foil shader as `mountFoilCardStage`, sharing a single offscreen WebGL2
 * context across the entire app and caching the result by card + treatment.
 */
export function renderFoilCardStill(
  options: FoilCardStillOptions,
): Promise<string | null> {
  const key = stillCacheKey(options);
  const cached = stillCache.get(key);
  if (cached) return Promise.resolve(cached);

  const pending = stillInFlight.get(key);
  if (pending) return pending;

  const task = (async (): Promise<string | null> => {
    const prewarm = getSharedStillRenderer();
    if (!prewarm) return null;
    const neon = options.neonColor ?? "pink";
    const pattern = options.patternKind ?? "mana_foil";
    const border = options.borderColor ?? "black";
    const cpuCacheKey = `${options.url}|${border}|${options.serialNumber ?? ""}`;
    // Keep the draw queue synchronous. Fetch maps and image during compilation.
    const [img, maps] = await Promise.all([
      loadImageCors(options.url),
      loadFinish(options.finish, pattern)?.catch(() => null) ?? null,
      prewarm.compilePromise,
    ]);
    if (!img || (!maps && options.finish !== "nonfoil")) {
      maps?.release();
      return null;
    }
    return new Promise<string | null>((resolve) => {
      const enqueueDraw = (): void => {
        sharedWebGLStudio.enqueueStill(() => {
          const ctx = getSharedStillRenderer();
          if (!ctx) {
            resolve(null);
            return;
          }
          if (!ctx.compiled) {
            void ctx.compilePromise.then(enqueueDraw);
            return;
          }
          let baked: BakedCardMaps | null = null;
          try {
            baked = buildCardTextures(
              img,
              ctx.renderer.capabilities.getMaxAnisotropy(),
              border,
              options.serialNumber,
              options.printSize ? undefined : cpuCacheKey,
            );
            bindCard(ctx.uniforms, baked, border, options.serialNumber);
            ctx.uniforms.uOriginalFrame.value = frameIndex(options.originalFrame);
            bindFinish(ctx.uniforms, maps, options.finish, neon, pattern);
            ctx.roundMesh.visible = !options.squareCorners;
            ctx.squareMesh.visible = Boolean(options.squareCorners);
            const vp = options.printSize
              ? sharedWebGLStudio.prepareViewport(1062, 1482)
              : sharedWebGLStudio.prepareViewport(STILL_W, STILL_H);
            if (!vp) {
              resolve(null);
              return;
            }
            vp.renderer.toneMappingExposure = 1.0;
            vp.renderer.render(ctx.scene, ctx.camera);

            const dataUrl = sharedWebGLStudio.captureRegionDataUrl(
              vp.pixelW,
              vp.pixelH,
              vp.srcY,
              "image/png",
            );
            if (!dataUrl) {
              resolve(null);
              return;
            }
            if (options.printSize) {
              resolve(dataUrl);
              return;
            }
            if (stillCache.size >= STILL_CACHE_MAX) {
              const oldestKey = stillCache.keys().next().value;
              if (oldestKey !== undefined) stillCache.delete(oldestKey);
            }
            stillCache.set(key, dataUrl);
            resolve(dataUrl);
          } catch {
            resolve(null);
          } finally {
            baked?.cardTex.dispose();
            baked?.maskTex.dispose();
            baked?.normalTex.dispose();
            ctx.uniforms.uCardTex.value = null;
            ctx.uniforms.uMaskTex.value = null;
            ctx.uniforms.uNormalTex.value = null;
            ctx.uniforms.uField.value = null;
            ctx.uniforms.uSpectrum.value = null;
            ctx.uniforms.uPatternTex.value = null;
          }
        });
      };
      enqueueDraw();
    }).finally(() => maps?.release());
  })().finally(() => {
    stillInFlight.delete(key);
  });

  stillInFlight.set(key, task);
  return task;
}
