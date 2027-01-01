import * as THREE from "three";
import type { Stage3DCameraSpec, StudioLightingPreset } from "./types";

const MAX_STILL_CACHE_ENTRIES = 320;
const MAX_STILL_BITMAP_CACHE_ENTRIES = 160;
const STILL_FRAME_BUDGET_MS = 8;

export interface LiveStudioEntry {
  readonly id: string;
  /** Return false when idle so the studio skips rendering this entry. */
  isActive: () => boolean;
  /** Render this entry using the shared offscreen renderer and blit to its 2D canvas. */
  render: (
    renderer: THREE.WebGLRenderer,
    nowMs: number,
    dtSec: number,
  ) => void;
}

function buildStudioEnvironment(
  renderer: THREE.WebGLRenderer,
  preset: StudioLightingPreset,
): THREE.Texture {
  const pmrem = new THREE.PMREMGenerator(renderer);
  const envScene = new THREE.Scene();

  const configs: Record<
    StudioLightingPreset,
    Array<{
      color: number;
      intensity: number;
      pos: [number, number, number];
      scale: [number, number, number];
    }>
  > = {
    studio: [
      { color: 0xfff4df, intensity: 3.4, pos: [4, 5, 5], scale: [6, 4, 0.2] },
      { color: 0xaad0ff, intensity: 1.9, pos: [-5, 2.5, 4], scale: [5, 4, 0.2] },
      { color: 0xf0c97e, intensity: 2.1, pos: [0, 3.5, -5], scale: [7, 3, 0.2] },
      { color: 0x263146, intensity: 0.9, pos: [0, -4, 0], scale: [10, 0.2, 10] },
    ],
    emblem: [
      { color: 0xfff2d6, intensity: 4.2, pos: [3.5, 4.5, 4.5], scale: [5, 5, 0.2] },
      { color: 0xdbe9ff, intensity: 2.8, pos: [-4.5, 2.0, 3.5], scale: [5, 4, 0.2] },
      { color: 0xffd78a, intensity: 3.2, pos: [0, 5.5, -3.5], scale: [7, 3, 0.2] },
      { color: 0x2b3446, intensity: 1.1, pos: [0, -4, 0], scale: [10, 0.2, 10] },
    ],
    foil: [
      // Front (+Z) studio softboxes for card fronts / foil stages
      { color: 0xffffff, intensity: 3.8, pos: [3.5, 4.0, 5.0], scale: [6, 6, 0.2] },
      { color: 0xb6d8ff, intensity: 2.4, pos: [-4.5, 1.5, 4.0], scale: [5, 5, 0.2] },
      { color: 0xffe4b8, intensity: 2.6, pos: [0, -3.5, 4.5], scale: [6, 3, 0.2] },
      // Back (-Z) wrap-around studio softboxes so sleeve backs (facing -Z) reflect
      // warm/cool softboxes instead of a black void on metallic/PBR sleeves.
      { color: 0xfff4e0, intensity: 3.8, pos: [-3.5, 4.0, -5.0], scale: [6, 6, 0.2] },
      { color: 0xc2ddff, intensity: 2.6, pos: [4.5, 1.8, -4.2], scale: [5, 5, 0.2] },
      { color: 0xffe0a8, intensity: 2.4, pos: [0, -3.2, -4.5], scale: [6, 3, 0.2] },
      { color: 0xeef3ff, intensity: 1.6, pos: [0, 5.5, 0], scale: [8, 0.2, 8] },
    ],
    dice: [
      { color: 0xfff3de, intensity: 4.0, pos: [4.5, 6.0, 5.2], scale: [6, 4, 0.2] },
      { color: 0x8ec4ff, intensity: 2.6, pos: [-5.0, 3.6, -4.5], scale: [6, 4, 0.2] },
      { color: 0xd4b36a, intensity: 1.8, pos: [0, -4.5, 2.5], scale: [8, 0.2, 8] },
    ],
    neutral: [
      { color: 0xffffff, intensity: 2.6, pos: [4, 5, 5], scale: [6, 5, 0.2] },
      { color: 0xdce6f5, intensity: 1.6, pos: [-4, 2, 4], scale: [5, 4, 0.2] },
      { color: 0x333c4d, intensity: 0.7, pos: [0, -4, 0], scale: [10, 0.2, 10] },
    ],
  };

  for (const panel of configs[preset]) {
    const mat = new THREE.MeshBasicMaterial({
      color: new THREE.Color(panel.color).multiplyScalar(panel.intensity),
      side: THREE.DoubleSide,
    });
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), mat);
    mesh.position.set(...panel.pos);
    mesh.scale.set(...panel.scale);
    mesh.lookAt(0, 0, 0);
    envScene.add(mesh);
  }

  const target = pmrem.fromScene(envScene, 0.035);
  envScene.traverse((obj) => {
    if (obj instanceof THREE.Mesh) {
      obj.geometry.dispose();
      if (obj.material instanceof THREE.Material) obj.material.dispose();
    }
  });
  pmrem.dispose();
  return target.texture;
}

export function createStudioLights(preset: StudioLightingPreset): THREE.Light[] {
  if (preset === "dice") {
    const key = new THREE.DirectionalLight(0xfff1dc, 2.1);
    key.position.set(4.5, 6.0, 5.2);
    const rim = new THREE.DirectionalLight(0x8ec4ff, 1.4);
    rim.position.set(-5.0, 3.6, -4.5);
    const under = new THREE.DirectionalLight(0xd4b36a, 0.45);
    under.position.set(0, -4.5, 2.5);
    return [key, rim, under];
  }
  const hemi = new THREE.HemisphereLight(0xf6efe0, 0x1a2232, 0.92);
  const key = new THREE.DirectionalLight(0xfff4df, preset === "emblem" ? 1.8 : 1.55);
  key.position.set(3.2, 4.8, 5.2);
  const fill = new THREE.DirectionalLight(0x88b4e8, 0.65);
  fill.position.set(-4.2, 1.6, 3.4);
  const rim = new THREE.DirectionalLight(0xf0c97e, 0.72);
  rim.position.set(0.8, 2.4, -4.6);
  return [hemi, key, fill, rim];
}

export function autoFrameCamera(
  camera: THREE.PerspectiveCamera,
  object: THREE.Object3D,
  spec?: Stage3DCameraSpec,
): void {
  if (spec?.fov) {
    camera.fov = spec.fov;
    camera.updateProjectionMatrix();
  }
  if (spec?.position) {
    camera.position.set(...spec.position);
    camera.lookAt(...(spec.lookAt ?? [0, 0, 0]));
    return;
  }
  const box = new THREE.Box3().setFromObject(object);
  const sphere = new THREE.Sphere();
  box.getBoundingSphere(sphere);
  const radius = Math.max(sphere.radius, 0.25);
  const vFovRad = (camera.fov * Math.PI) / 180;
  const hFovRad = 2 * Math.atan(Math.tan(vFovRad / 2) * camera.aspect);
  const distV = radius / Math.sin(vFovRad / 2);
  const distH = radius / Math.sin(hFovRad / 2);
  const distance = Math.max(distV, distH) * 1.18;
  camera.position.set(
    sphere.center.x,
    sphere.center.y + radius * 0.14,
    sphere.center.z + distance,
  );
  camera.lookAt(sphere.center);
}

/**
 * Single shared WebGL2 studio core for all non-match 3D rendering in Spellwake.
 * Guarantees at most ONE WebGL context for every deck box, booster pack,
 * sealed product, foil card, sleeve, dice set, playmat, wear effect, and rank seal.
 */
class SharedWebGLStudio {
  private renderer: THREE.WebGLRenderer | null = null;
  private contextLost = false;
  private bufferW = 0;
  private bufferH = 0;
  private lastLargeBufferUseMs = 0;
  private shrinkTimer: ReturnType<typeof setTimeout> | null = null;
  private scratchCanvas: HTMLCanvasElement | null = null;
  private readonly envCache = new Map<StudioLightingPreset, THREE.Texture>();
  private readonly stillCache = new Map<string, string>();
  private readonly stillBitmapCache = new Map<string, ImageBitmap>();
  private readonly stillQueue: Array<() => void> = [];
  private readonly liveEntries = new Map<string, LiveStudioEntry>();
  private readonly activeInteractions = new Set<string>();
  private readonly idleInteractionWaiters = new Set<() => void>();
  private readonly targetCtxCache = new WeakMap<
    HTMLCanvasElement,
    CanvasRenderingContext2D
  >();
  private rafId: number | null = null;
  private lastFrameMs = 0;
  private visibilityBound = false;
  private readonly contextRestoredListeners = new Set<() => void>();

  /** Subscribe to WebGL context-restored events to invalidate cached GPU textures. */
  onContextRestored(listener: () => void): () => void {
    this.contextRestoredListeners.add(listener);
    return () => {
      this.contextRestoredListeners.delete(listener);
    };
  }

  private ensureVisibilityWake(): void {
    if (this.visibilityBound || typeof document === "undefined") return;
    this.visibilityBound = true;
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && (this.liveEntries.size > 0 || this.stillQueue.length > 0)) {
        this.wake();
      }
    });
  }

  getRenderer(): THREE.WebGLRenderer | null {
    if (this.contextLost) return null;
    this.ensureVisibilityWake();
    if (this.renderer) return this.renderer;
    if (typeof document === "undefined") return null;
    try {
      const renderer = new THREE.WebGLRenderer({
        antialias: true,
        alpha: true,
        preserveDrawingBuffer: false,
        powerPreference: "high-performance",
      });
      // Unblock KHR_parallel_shader_compile: Three.js defaults checkShaderErrors to
      // true, which synchronously calls getProgramInfoLog right after linkProgram and
      // stalls the main thread 1-3.5s on Windows ANGLE/D3D11 during cold shader compile.
      renderer.debug.checkShaderErrors = false;
      renderer.transmissionResolutionScale = 0.5;
      renderer.outputColorSpace = THREE.SRGBColorSpace;
      renderer.toneMapping = THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = 1.08;
      renderer.domElement.addEventListener("webglcontextlost", (event) => {
        event.preventDefault();
        this.contextLost = true;
      });
      renderer.domElement.addEventListener("webglcontextrestored", () => {
        this.contextLost = false;
        this.bufferW = 0;
        this.bufferH = 0;
        this.envCache.clear();
        for (const listener of this.contextRestoredListeners) {
          try {
            listener();
          } catch {
            // Isolate listener errors on context restore.
          }
        }
        this.wake();
      });
      this.renderer = renderer;
      return renderer;
    } catch {
      return null;
    }
  }

  getEnvironment(preset: StudioLightingPreset): THREE.Texture | null {
    const existing = this.envCache.get(preset);
    if (existing) return existing;
    const renderer = this.getRenderer();
    if (!renderer) return null;
    const tex = buildStudioEnvironment(renderer, preset);
    this.envCache.set(preset, tex);
    return tex;
  }

  getCachedStill(cacheKey: string): string | null {
    const hit = this.stillCache.get(cacheKey);
    if (hit === undefined) return null;
    // Refresh LRU order.
    this.stillCache.delete(cacheKey);
    this.stillCache.set(cacheKey, hit);
    return hit;
  }

  setCachedStill(cacheKey: string, dataUrl: string): void {
    if (this.stillCache.has(cacheKey)) {
      this.stillCache.delete(cacheKey);
    } else if (this.stillCache.size >= MAX_STILL_CACHE_ENTRIES) {
      const oldest = this.stillCache.keys().next().value;
      if (oldest !== undefined) this.stillCache.delete(oldest);
    }
    this.stillCache.set(cacheKey, dataUrl);
  }

  getCachedStillBitmap(cacheKey: string): ImageBitmap | null {
    const hit = this.stillBitmapCache.get(cacheKey);
    if (!hit) return null;
    if (hit.width === 0 || hit.height === 0) {
      this.stillBitmapCache.delete(cacheKey);
      return null;
    }
    // Refresh LRU order.
    this.stillBitmapCache.delete(cacheKey);
    this.stillBitmapCache.set(cacheKey, hit);
    return hit;
  }

  setCachedStillBitmap(cacheKey: string, bitmap: ImageBitmap): ImageBitmap {
    const existing = this.stillBitmapCache.get(cacheKey);
    if (existing && existing.width > 0 && existing.height > 0) {
      // Keep the existing live bitmap so concurrent callers holding it never observe
      // a closed ImageBitmap, and close the redundant newly captured copy instead.
      this.stillBitmapCache.delete(cacheKey);
      this.stillBitmapCache.set(cacheKey, existing);
      if (existing !== bitmap) bitmap.close();
      return existing;
    }
    if (existing) {
      this.stillBitmapCache.delete(cacheKey);
    } else if (this.stillBitmapCache.size >= MAX_STILL_BITMAP_CACHE_ENTRIES) {
      const oldestKey = this.stillBitmapCache.keys().next().value;
      if (oldestKey !== undefined) {
        const oldest = this.stillBitmapCache.get(oldestKey);
        this.stillBitmapCache.delete(oldestKey);
        if (oldest) {
          // Defer close briefly so any in-flight microtask painting this bitmap finishes first.
          setTimeout(() => oldest.close(), 1000);
        }
      }
    }
    this.stillBitmapCache.set(cacheKey, bitmap);
    return bitmap;
  }

  /** Clear cached stills (useful for tests or asset hot-reload). */
  clearStillCache(): void {
    this.stillCache.clear();
    for (const bmp of this.stillBitmapCache.values()) {
      bmp.close();
    }
    this.stillBitmapCache.clear();
  }

  enqueueStill(task: () => void, prioritize = false): () => void {
    if (prioritize) {
      this.stillQueue.unshift(task);
    } else {
      this.stillQueue.push(task);
    }
    this.wake();
    return () => {
      const idx = this.stillQueue.indexOf(task);
      if (idx !== -1) this.stillQueue.splice(idx, 1);
    };
  }

  registerLive(entry: LiveStudioEntry): () => void {
    this.liveEntries.set(entry.id, entry);
    this.wake();
    return () => {
      this.liveEntries.delete(entry.id);
    };
  }

  /**
   * Mark a live stage as actively being dragged/orbited so background still
   * tile captures pause until the user releases the pointer.
   */
  setInteracting(id: string, interacting: boolean): void {
    const wasInteracting = this.activeInteractions.size > 0;
    if (interacting) {
      this.activeInteractions.add(id);
    } else {
      this.activeInteractions.delete(id);
    }
    const isNowInteracting = this.activeInteractions.size > 0;
    if (wasInteracting && !isNowInteracting) {
      const waiters = Array.from(this.idleInteractionWaiters);
      this.idleInteractionWaiters.clear();
      for (const resolve of waiters) resolve();
      if (this.stillQueue.length > 0 || this.liveEntries.size > 0) {
        this.wake();
      }
    }
  }

  /** Returns true while any live 3D stage is actively being dragged or orbited. */
  isInteracting(): boolean {
    return this.activeInteractions.size > 0;
  }

  /** Resolves immediately when no live 3D stage is actively dragging, or once drags end. */
  waitUntilNotInteracting(signal?: AbortSignal): Promise<void> {
    if (this.activeInteractions.size === 0 || signal?.aborted) {
      return Promise.resolve();
    }
    return new Promise<void>((resolve) => {
      let settled = false;
      const finish = (): void => {
        if (settled) return;
        settled = true;
        this.idleInteractionWaiters.delete(finish);
        signal?.removeEventListener("abort", finish);
        resolve();
      };
      this.idleInteractionWaiters.add(finish);
      signal?.addEventListener("abort", finish, { once: true });
    });
  }

  /**
   * Balanced DPR for shared-studio 3D previews: crisp Retina resolution at rest
   * (`<= 1.5`) and lower fillrate (`<= 1.25`) while actively orbiting/dragging.
   */
  previewDpr(interacting = false): number {
    const raw = typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1;
    return Math.min(raw, interacting ? 1.25 : 1.5);
  }

  /** Wake the shared RAF loop when an entry becomes active (e.g. on hover). */
  wake(): void {
    if (this.rafId !== null || typeof window === "undefined") return;
    this.lastFrameMs = performance.now();
    this.rafId = window.requestAnimationFrame(this.tick);
  }

  private scheduleIdleShrink(): void {
    const SOFT_BUFFER_CAP = 1024;
    if (this.bufferW <= SOFT_BUFFER_CAP && this.bufferH <= SOFT_BUFFER_CAP) {
      return;
    }
    if (this.shrinkTimer !== null) return;
    this.shrinkTimer = setTimeout(() => {
      this.shrinkTimer = null;
      const renderer = this.getRenderer();
      if (!renderer || renderer.getContext().isContextLost()) return;
      if (performance.now() - this.lastLargeBufferUseMs < 14_000) {
        this.scheduleIdleShrink();
        return;
      }
      if (this.bufferW > SOFT_BUFFER_CAP || this.bufferH > SOFT_BUFFER_CAP) {
        const nextW = Math.min(this.bufferW, SOFT_BUFFER_CAP);
        const nextH = Math.min(this.bufferH, SOFT_BUFFER_CAP);
        renderer.setPixelRatio(1);
        renderer.setSize(nextW, nextH, false);
        this.bufferW = nextW;
        this.bufferH = nextH;
      }
    }, 15_000);
  }

  /**
   * Grow the shared offscreen WebGL drawing buffer monotonically to fit at least
   * `(pixelW, pixelH)` and configure a bottom-left scissor+viewport so concurrent
   * consumers of different sizes never thrash GPU backbuffer reallocations.
   *
   * Clamps proportionally to preserve aspect ratio on ultra-wide/4K displays and
   * releases oversized buffers (>1024px) back to 1024px after 15s without large use.
   *
   * Returns `srcY = bufferH - pixelH` for top-left-origin 2D `drawImage` / `createImageBitmap`.
   */
  prepareViewport(
    pixelW: number,
    pixelH: number,
  ): {
    renderer: THREE.WebGLRenderer;
    pixelW: number;
    pixelH: number;
    srcY: number;
  } | null {
    const renderer = this.getRenderer();
    if (!renderer) return null;
    const rawW = Math.max(1, Math.round(pixelW));
    const rawH = Math.max(1, Math.round(pixelH));
    const maxDim = Math.min(2880, renderer.capabilities.maxTextureSize || 2048);
    const scale = Math.min(1, maxDim / Math.max(rawW, rawH));
    const w = Math.max(1, Math.round(rawW * scale));
    const h = Math.max(1, Math.round(rawH * scale));
    const nextW = Math.max(this.bufferW, w);
    const nextH = Math.max(this.bufferH, h);
    if (
      nextW !== this.bufferW ||
      nextH !== this.bufferH ||
      renderer.domElement.width !== this.bufferW ||
      renderer.domElement.height !== this.bufferH
    ) {
      renderer.setPixelRatio(1);
      renderer.setSize(nextW, nextH, false);
      this.bufferW = nextW;
      this.bufferH = nextH;
    }
    if (w > 1024 || h > 1024) {
      this.lastLargeBufferUseMs = performance.now();
      this.scheduleIdleShrink();
    }
    renderer.shadowMap.enabled = false;
    renderer.setViewport(0, 0, w, h);
    renderer.setScissor(0, 0, w, h);
    renderer.setScissorTest(true);
    renderer.setClearColor(0x000000, 0);
    renderer.clear(true, true, true);
    return {
      renderer,
      pixelW: w,
      pixelH: h,
      srcY: this.bufferH - h,
    };
  }

  /** Copy the prepared sub-region of the shared WebGL buffer into a data URL. */
  captureRegionDataUrl(
    pixelW: number,
    pixelH: number,
    srcY: number,
    mimeType = "image/png",
    quality?: number,
  ): string | null {
    const renderer = this.getRenderer();
    if (!renderer || typeof document === "undefined") return null;
    if (!this.scratchCanvas) {
      this.scratchCanvas = document.createElement("canvas");
    }
    const scratch = this.scratchCanvas;
    if (scratch.width !== pixelW || scratch.height !== pixelH) {
      scratch.width = pixelW;
      scratch.height = pixelH;
    }
    const ctx = scratch.getContext("2d");
    if (!ctx) return null;
    ctx.clearRect(0, 0, pixelW, pixelH);
    ctx.drawImage(
      renderer.domElement,
      0,
      srcY,
      pixelW,
      pixelH,
      0,
      0,
      pixelW,
      pixelH,
    );
    const encoded = scratch.toDataURL(mimeType, quality);
    if (
      mimeType === "image/webp" &&
      !encoded.startsWith("data:image/webp") &&
      !encoded.startsWith("data:image/png")
    ) {
      return scratch.toDataURL("image/png");
    }
    return encoded;
  }

  /** Copy the prepared sub-region of the shared WebGL buffer into an ImageBitmap. */
  captureRegionBitmap(
    pixelW: number,
    pixelH: number,
    srcY: number,
  ): Promise<ImageBitmap> {
    const renderer = this.getRenderer();
    if (!renderer || typeof document === "undefined") {
      return Promise.reject(new Error("Shared WebGL studio renderer unavailable."));
    }
    if (!this.scratchCanvas) {
      this.scratchCanvas = document.createElement("canvas");
    }
    const scratch = this.scratchCanvas;
    if (scratch.width !== pixelW || scratch.height !== pixelH) {
      scratch.width = pixelW;
      scratch.height = pixelH;
    }
    const ctx = scratch.getContext("2d");
    if (!ctx) {
      return Promise.reject(new Error("Shared WebGL scratch canvas unavailable."));
    }
    // Blit synchronously before WebGL discards the drawing buffer.
    ctx.clearRect(0, 0, pixelW, pixelH);
    ctx.drawImage(
      renderer.domElement,
      0,
      srcY,
      pixelW,
      pixelH,
      0,
      0,
      pixelW,
      pixelH,
    );
    return createImageBitmap(scratch);
  }

  /** Render a single scene into a 2D canvas using the shared WebGL renderer. */
  renderAndBlit(
    scene: THREE.Scene,
    camera: THREE.PerspectiveCamera,
    targetCanvas: HTMLCanvasElement,
    width: number,
    height: number,
    dpr: number,
    exposure = 1.08,
  ): boolean {
    const vp = this.prepareViewport(
      Math.max(1, Math.round(width * dpr)),
      Math.max(1, Math.round(height * dpr)),
    );
    if (!vp) return false;
    const { renderer, pixelW, pixelH, srcY } = vp;
    if (targetCanvas.width !== pixelW || targetCanvas.height !== pixelH) {
      targetCanvas.width = pixelW;
      targetCanvas.height = pixelH;
    }
    renderer.toneMappingExposure = exposure;
    camera.aspect = width / Math.max(height, 1);
    camera.updateProjectionMatrix();
    renderer.render(scene, camera);

    let ctx = this.targetCtxCache.get(targetCanvas);
    if (!ctx) {
      const created = targetCanvas.getContext("2d");
      if (!created) return false;
      this.targetCtxCache.set(targetCanvas, created);
      ctx = created;
    }
    ctx.clearRect(0, 0, pixelW, pixelH);
    ctx.drawImage(
      renderer.domElement,
      0,
      srcY,
      pixelW,
      pixelH,
      0,
      0,
      pixelW,
      pixelH,
    );
    return true;
  }

  private readonly tick = (nowMs: number): void => {
    this.rafId = null;
    const dtSec = Math.min(Math.max((nowMs - this.lastFrameMs) / 1000, 0.001), 0.1);
    this.lastFrameMs = nowMs;

    const renderer = this.getRenderer();
    let anyActive = false;

    if (renderer) {
      for (const entry of this.liveEntries.values()) {
        if (!entry.isActive()) continue;
        anyActive = true;
        try {
          entry.render(renderer, nowMs, dtSec);
        } catch {
          // Isolate per-entry errors so one broken subject never halts other models.
        }
      }

      // Process queued stills within a tight frame budget so scrolling never janks,
      // and pause offscreen tile renders while the user is actively dragging a live stage.
      if (this.activeInteractions.size === 0) {
        const budgetStart = performance.now();
        while (this.stillQueue.length > 0) {
          const job = this.stillQueue.shift();
          if (job) {
            try {
              job();
            } catch {
              // Isolate individual still render failures.
            }
          }
          if (performance.now() - budgetStart >= STILL_FRAME_BUDGET_MS) {
            break;
          }
        }
      }
    }

    if (anyActive || (this.stillQueue.length > 0 && this.activeInteractions.size === 0)) {
      this.rafId = window.requestAnimationFrame(this.tick);
    }
  };
}

export const sharedWebGLStudio = new SharedWebGLStudio();

export interface HeroWebGLClaim {
  readonly renderer: THREE.WebGLRenderer;
  readonly canvas: HTMLCanvasElement;
  getEnvironment: (preset: StudioLightingPreset) => THREE.Texture | null;
  render: (
    scene: THREE.Scene,
    camera: THREE.PerspectiveCamera,
    width: number,
    height: number,
    dpr: number,
    exposure?: number,
  ) => boolean;
  release: () => void;
}

/**
 * Dedicated singleton onscreen WebGL2 stage for the single active hero 3D
 * preview (Cosmetics sleeve/back/dice/pet showcase). Renders directly to the
 * GPU swapchain without `ctx2d.drawImage(webglCanvas)` readback/blit stalls,
 * matching in-game `live-match-scene` frame pacing while using at most one
 * reusable WebGL context across item switches.
 */
class HeroWebGLStage {
  private renderer: THREE.WebGLRenderer | null = null;
  private contextLost = false;
  private claimed = false;
  private lastW = 0;
  private lastH = 0;
  private lastDpr = 0;
  private readonly envCache = new Map<StudioLightingPreset, THREE.Texture>();
  private readonly contextRestoredListeners = new Set<() => void>();

  onContextRestored(listener: () => void): () => void {
    this.contextRestoredListeners.add(listener);
    return () => {
      this.contextRestoredListeners.delete(listener);
    };
  }

  private getRenderer(): THREE.WebGLRenderer | null {
    if (this.contextLost) return null;
    if (this.renderer) return this.renderer;
    if (typeof document === "undefined") return null;
    try {
      const renderer = new THREE.WebGLRenderer({
        antialias: true,
        alpha: true,
        preserveDrawingBuffer: false,
        powerPreference: "high-performance",
      });
      renderer.debug.checkShaderErrors = false;
      renderer.transmissionResolutionScale = 0.5;
      renderer.outputColorSpace = THREE.SRGBColorSpace;
      renderer.toneMapping = THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure = 1.08;
      renderer.domElement.addEventListener("webglcontextlost", (event) => {
        event.preventDefault();
        this.contextLost = true;
      });
      renderer.domElement.addEventListener("webglcontextrestored", () => {
        this.contextLost = false;
        this.lastW = 0;
        this.lastH = 0;
        this.lastDpr = 0;
        this.envCache.clear();
        for (const listener of this.contextRestoredListeners) {
          try {
            listener();
          } catch {
            // Isolate listener errors on context restore.
          }
        }
      });
      this.renderer = renderer;
      return renderer;
    } catch {
      return null;
    }
  }

  private getEnv(preset: StudioLightingPreset): THREE.Texture | null {
    const existing = this.envCache.get(preset);
    if (existing) return existing;
    const renderer = this.getRenderer();
    if (!renderer) return null;
    const tex = buildStudioEnvironment(renderer, preset);
    this.envCache.set(preset, tex);
    return tex;
  }

  claim(container: HTMLElement): HeroWebGLClaim | null {
    if (this.claimed) return null;
    const renderer = this.getRenderer();
    if (!renderer) return null;
    this.claimed = true;

    const canvas = renderer.domElement;
    canvas.style.display = "block";
    canvas.style.width = "100%";
    canvas.style.height = "100%";
    canvas.style.touchAction = "none";
    container.replaceChildren(canvas);

    let released = false;
    return {
      renderer,
      canvas,
      getEnvironment: (preset) => (released ? null : this.getEnv(preset)),
      render: (scene, camera, width, height, dpr, exposure = 1.08) => {
        if (released || this.contextLost) return false;
        const w = Math.max(1, Math.round(width));
        const h = Math.max(1, Math.round(height));
        const clampedDpr = Math.min(Math.max(dpr, 1), 2);
        if (w !== this.lastW || h !== this.lastH || clampedDpr !== this.lastDpr) {
          renderer.setPixelRatio(clampedDpr);
          renderer.setSize(w, h, false);
          this.lastW = w;
          this.lastH = h;
          this.lastDpr = clampedDpr;
        }
        renderer.shadowMap.enabled = false;
        renderer.setScissorTest(false);
        renderer.setViewport(0, 0, w, h);
        renderer.setClearColor(0x000000, 0);
        renderer.toneMappingExposure = exposure;
        camera.aspect = w / Math.max(h, 1);
        camera.updateProjectionMatrix();
        renderer.clear(true, true, true);
        renderer.render(scene, camera);
        return true;
      },
      release: () => {
        if (released) return;
        released = true;
        this.claimed = false;
        if (!this.contextLost) {
          try {
            renderer.setClearColor(0x000000, 0);
            renderer.clear(true, true, true);
          } catch {
            // Ignore cleanup errors if context was lost during teardown.
          }
        }
        if (canvas.parentElement === container) {
          canvas.remove();
        }
      },
    };
  }
}

export const heroWebGLStage = new HeroWebGLStage();
