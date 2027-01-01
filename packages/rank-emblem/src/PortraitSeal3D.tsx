import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import type { PortraitSealId } from "./emblem-spec";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import { createEmblemStudioEnvironment } from "./emblem-studio";
import {
  buildSealGemOverlays,
  type DisposableGemAttachment,
} from "./seal-gem-overlays";

export interface PortraitCropRect {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
}

export interface PortraitSeal3DProps {
  /** Canonical 27-seal identifier (default-unbadged, ranked-*, or patreon-*). */
  sealId: PortraitSealId;
  /** Base URL serving `<sealId>.glb` files (e.g. `/seals/glb` or CDN base). */
  glbBaseUrl: string;
  /** Optional Scryfall / player portrait art URL rendered inside the recessed circular aperture. */
  portraitUrl?: string | null | undefined;
  /** Optional normalized crop `{ x: 0..1, y: 0..1, scale >= 1 }` matching CroppedArt. */
  portraitCrop?: PortraitCropRect | null | undefined;
  /** Fallback 2D WebP URL shown only if WebGL or GLB loading fails. */
  fallbackImageUrl?: string | null | undefined;
  /** Rendered square CSS pixel size (default 220). */
  size?: number | undefined;
  /** Stretch to fill parent container instead of fixed CSS pixel dimensions. */
  fitContainer?: boolean | undefined;
  /** Enable pointer drag to inspect the seal in 3D (default true). */
  interactive?: boolean | undefined;
  /** Enable gentle showcase sway animation (default true, disabled under reduced motion). */
  sway?: boolean | undefined;
  /** Optional normalized cursor hover vector `(-1..1)` from a parent card for crisp 3D tilt without CSS scaling. */
  hoverTilt?: { readonly x: number; readonly y: number } | null | undefined;
  /** Optional callback fired once the first 3D seal frame has been rendered. */
  onReady?: (() => void) | undefined;
  className?: string | undefined;
  ariaLabel?: string | undefined;
}

const MAX_ROT_Y = 0.52;
const MAX_ROT_X = 0.36;
const REST_ROT_X = 0.03;
// Calibrated to match the baked 2D WebP orthographic span (ORTHO_SCALE = 2.08
// at FOV 32deg -> 2.08 / (2 * tan(16deg)) = 3.627 + ~0.05 front Z relief)
// so 2D->3D hover transitions never jump in size.
const CAMERA_FOV_DEG = 32;
const CAMERA_Z = 3.68;
const HOVER_CAMERA_Z = 3.68;
// Every 3D seal GLB maps PortraitAperture UVs [0, 1] across 1.200 world units
// at z = +0.008. At CAMERA_Z / CAMERA_FOV_DEG that UV square spans ~56.98% of
// the canvas, whereas 2D `CroppedArt` sizes artwork inside a 61.5% `.clip` box.
// Scaling the virtual clip box by this ratio keeps 2D and 3D artwork framing
// pixel-identical for both default and custom player crops.
const APERTURE_UV_WORLD_SPAN = 1.2;
const APERTURE_Z = 0.008;
const CSS_CLIP_FRACTION = 0.615;
const APERTURE_VIEW_SPAN =
  2 * (CAMERA_Z - APERTURE_Z) * Math.tan((CAMERA_FOV_DEG * Math.PI) / 360);
export const PORTRAIT_3D_CLIP_SCALE =
  CSS_CLIP_FRACTION / (APERTURE_UV_WORLD_SPAN / APERTURE_VIEW_SPAN);

const MIN_PORTRAIT_ZOOM = 1;
const MAX_PORTRAIT_ZOOM = 3;

const MAX_TEMPLATE_CACHE = 32;
const MAX_PORTRAIT_SOURCE_CACHE = 64;
const gltfLoader = new GLTFLoader();
const templateCache = new Map<string, Promise<THREE.Group>>();
const portraitSourceCache = new Map<string, Promise<CanvasImageSource | null>>();

function setBoundedCache<K, V>(map: Map<K, V>, key: K, value: V, max: number): void {
  if (map.has(key)) map.delete(key);
  map.set(key, value);
  while (map.size > max) {
    const oldest = map.keys().next().value;
    if (oldest === undefined) break;
    map.delete(oldest);
  }
}

type SharedPortraitTexEntry = {
  texture: THREE.CanvasTexture;
  refs: number;
};
const sharedPortraitTexCache = new Map<string, SharedPortraitTexEntry>();
const sharedPortraitTexPending = new Map<string, Promise<THREE.CanvasTexture | null>>();

type SharedRenderEntry = {
  readonly scene: THREE.Scene;
  readonly camera: THREE.PerspectiveCamera;
  readonly getTargetCanvas: () => HTMLCanvasElement | null;
  readonly getPixelSize: () => number;
  readonly isLoaded: () => boolean;
  readonly isVisible: () => boolean;
  readonly isDragging: () => boolean;
  readonly isAnimating: () => boolean;
  readonly consumeDirty: () => boolean;
  readonly tick: (dt: number) => void;
  lastRenderedAt: number;
};

const MAX_SHARED_BUFFER_PX = 544;
const PASSIVE_FRAME_INTERVAL_MS = 33;
const LOADING_BACKOFF_INTERVAL_MS = 100;

/**
 * Single shared offscreen WebGL renderer for all mounted 3D portrait seals.
 * Keeps active WebGL contexts at 1 regardless of how many seals are visible,
 * preventing Chromium context eviction and cross-context texture failures.
 *
 * Uses a grow-only shared drawing buffer (never resizing per entry per frame)
 * so mixed hero (272px) and picker (144px) seals never thrash WebGL buffers
 * or Three.js transmission render targets.
 */
class SharedSealRenderer {
  private renderer: THREE.WebGLRenderer | null = null;
  private envTex: THREE.Texture | null = null;
  private entries = new Set<SharedRenderEntry>();
  private rafId = 0;
  private lastTime = 0;
  private initFailed = false;

  private ensureInitialized(): boolean {
    if (this.renderer) return true;
    if (this.initFailed) return false;
    try {
      const renderer = sharedWebGLStudio.getRenderer();
      if (!renderer) {
        this.initFailed = true;
        return false;
      }
      this.envTex = createEmblemStudioEnvironment(renderer);
      this.renderer = renderer;
      return true;
    } catch {
      this.initFailed = true;
      return false;
    }
  }

  private renderAndBlit(entry: SharedRenderEntry, dt: number, now: number): void {
    if (!this.renderer || !entry.isLoaded()) return;
    const target = entry.getTargetCanvas();
    if (!target) return;

    const px = entry.getPixelSize();
    const renderPx = Math.min(MAX_SHARED_BUFFER_PX, Math.max(96, px));
    const vp = sharedWebGLStudio.prepareViewport(renderPx, renderPx);
    if (!vp) return;

    entry.tick(dt);
    vp.renderer.toneMappingExposure = 1.12;
    vp.renderer.render(entry.scene, entry.camera);

    if (target.width !== px || target.height !== px) {
      target.width = px;
      target.height = px;
    }
    const ctx = target.getContext("2d");
    if (ctx) {
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.clearRect(0, 0, px, px);
      ctx.drawImage(
        vp.renderer.domElement,
        0,
        vp.srcY,
        vp.pixelW,
        vp.pixelH,
        0,
        0,
        px,
        px,
      );
    }
    entry.lastRenderedAt = now;
  }

  getEnvironment(): THREE.Texture | null {
    if (!this.ensureInitialized()) return null;
    return this.envTex;
  }

  /** Paint one entry immediately (e.g. right after its GLB or portrait finishes loading). */
  renderEntryNow(entry: SharedRenderEntry): void {
    if (!this.ensureInitialized()) return;
    entry.consumeDirty();
    this.renderAndBlit(entry, 0.001, performance.now());
  }

  private visibilityBound = false;

  private ensureVisibilityListener(): void {
    if (this.visibilityBound || typeof document === "undefined") return;
    this.visibilityBound = true;
    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && this.entries.size > 0 && this.rafId === 0) {
        this.lastTime = performance.now();
        this.rafId = requestAnimationFrame(this.frame);
      }
    });
  }

  subscribe(entry: SharedRenderEntry): boolean {
    if (!this.ensureInitialized()) return false;
    this.ensureVisibilityListener();
    this.entries.add(entry);
    if (this.rafId === 0) {
      this.lastTime = performance.now();
      this.rafId = requestAnimationFrame(this.frame);
    }
    return true;
  }

  unsubscribe(entry: SharedRenderEntry): void {
    this.entries.delete(entry);
    if (this.entries.size === 0 && this.rafId !== 0) {
      cancelAnimationFrame(this.rafId);
      this.rafId = 0;
    }
  }

  wake(): void {
    if (this.entries.size === 0 || !this.renderer) return;
    if (typeof document !== "undefined" && document.hidden) return;
    if (this.rafId === 0) {
      this.lastTime = performance.now();
      this.rafId = requestAnimationFrame(this.frame);
    }
  }

  private frame = (now: number): void => {
    if (
      this.entries.size === 0 ||
      !this.renderer ||
      (typeof document !== "undefined" && document.hidden)
    ) {
      this.rafId = 0;
      return;
    }
    const frameDt = Math.min(0.05, Math.max(0.001, (now - this.lastTime) / 1000));
    this.lastTime = now;

    // Back off passive sway redraws while sibling seals are still loading/parsing GLBs
    // so synchronous WebGL->2D blits never starve initial modal reveal.
    let hasPendingLoads = false;
    for (const entry of this.entries) {
      if (!entry.isLoaded() && entry.isVisible()) {
        hasPendingLoads = true;
        break;
      }
    }

    let anyActive = false;
    for (const entry of this.entries) {
      if (!entry.isLoaded() || !entry.isVisible()) continue;
      const dirty = entry.consumeDirty();
      const dragging = entry.isDragging();
      const animating = entry.isAnimating();
      if (!dirty && !dragging && !animating) continue;
      if (dragging || animating) anyActive = true;

      if (!dirty && !dragging) {
        const minInterval = hasPendingLoads
          ? LOADING_BACKOFF_INTERVAL_MS
          : PASSIVE_FRAME_INTERVAL_MS;
        if (entry.lastRenderedAt > 0 && now - entry.lastRenderedAt < minInterval) {
          continue;
        }
      }

      const dt =
        entry.lastRenderedAt > 0
          ? Math.min(0.1, Math.max(0.001, (now - entry.lastRenderedAt) / 1000))
          : frameDt;
      this.renderAndBlit(entry, dt, now);
    }

    if (anyActive || hasPendingLoads) {
      this.rafId = requestAnimationFrame(this.frame);
    } else {
      this.rafId = 0;
    }
  };
}

const sharedRenderer = new SharedSealRenderer();

function addStudioLights(scene: THREE.Scene, env: THREE.Texture | null): void {
  if (env) scene.environment = env;

  const hemi = new THREE.HemisphereLight(0xe4eeff, 0x1e1b26, 0.72);
  scene.add(hemi);

  const key = new THREE.DirectionalLight(0xfff4e0, 2.15);
  key.position.set(-2.6, 3.6, 5.2);
  scene.add(key);

  const fill = new THREE.DirectionalLight(0x8ec0ff, 1.1);
  fill.position.set(4.2, 1.2, 3.6);
  scene.add(fill);

  const rim = new THREE.DirectionalLight(0xffcf94, 1.5);
  rim.position.set(0.3, 3.2, -4.4);
  scene.add(rim);
}

/** Share one template's geometry and metals. Each instance owns its aperture and gems. */
export function createPortraitSealModel(
  template: THREE.Group,
  sealId: PortraitSealId,
  portrait: THREE.Texture | null,
) {
  const model = template.clone(true);
  const aperture = new THREE.MeshBasicMaterial({
    color: portrait ? 0xffffff : 0x1b212d,
    map: portrait,
    toneMapped: false,
    side: THREE.DoubleSide,
  });
  model.traverse((object) => {
    if (object instanceof THREE.Mesh && object.name === "PortraitAperture") object.material = aperture;
  });
  const gems = model.userData.integratedGems === true ? null : buildSealGemOverlays(sealId);
  if (gems) model.add(gems.group);
  return { model, aperture, gems };
}

export function loadSealTemplate(url: string): Promise<THREE.Group> {
  const cached = templateCache.get(url);
  if (cached) {
    templateCache.delete(url);
    templateCache.set(url, cached);
    return cached;
  }
  const p = gltfLoader.loadAsync(url).then((gltf) => {
    const root = gltf.scene;
    root.traverse((obj) => {
      if ((obj as THREE.Mesh).isMesh) {
        const mesh = obj as THREE.Mesh;
        const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
        for (const m of mats) {
          if (m && "envMapIntensity" in m) {
            (m as THREE.MeshStandardMaterial).envMapIntensity = 1.45;
          }
        }
      }
    });
    return root;
  });
  setBoundedCache(templateCache, url, p, MAX_TEMPLATE_CACHE);
  p.catch(() => {
    if (templateCache.get(url) === p) {
      templateCache.delete(url);
    }
  });
  return p;
}

function loadImageViaElement(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * Fetches portrait artwork with explicit CORS mode so Chromium's non-CORS `<img>`
 * cache cannot taint WebGL textures, caching decoded sources across all active seals.
 */
function loadPortraitImageSource(url: string): Promise<CanvasImageSource | null> {
  const cached = portraitSourceCache.get(url);
  if (cached) {
    portraitSourceCache.delete(url);
    portraitSourceCache.set(url, cached);
    return cached;
  }

  const promise = (async (): Promise<CanvasImageSource | null> => {
    try {
      const response = await fetch(url, { mode: "cors", credentials: "omit" });
      if (response.ok) {
        const blob = await response.blob();
        if (typeof createImageBitmap === "function") {
          return await createImageBitmap(blob);
        }
        const objectUrl = URL.createObjectURL(blob);
        try {
          const img = await loadImageViaElement(objectUrl);
          if (img) return img;
        } finally {
          URL.revokeObjectURL(objectUrl);
        }
      }
    } catch {
      // Fall back to direct CORS Image load below.
    }
    return loadImageViaElement(url);
  })();

  setBoundedCache(portraitSourceCache, url, promise, MAX_PORTRAIT_SOURCE_CACHE);
  void promise.then((source) => {
    if (source === null && portraitSourceCache.get(url) === promise) {
      portraitSourceCache.delete(url);
    }
  });
  return promise;
}

function imageDimensions(source: CanvasImageSource): { width: number; height: number } {
  if ("naturalWidth" in source && typeof source.naturalWidth === "number") {
    return {
      width: Math.max(1, source.naturalWidth),
      height: Math.max(1, source.naturalHeight),
    };
  }
  if (
    "width" in source &&
    typeof source.width === "number" &&
    "height" in source &&
    typeof source.height === "number"
  ) {
    return {
      width: Math.max(1, source.width),
      height: Math.max(1, source.height),
    };
  }
  return { width: 512, height: 512 };
}

/**
 * Computes the exact canvas draw rectangle for the 3D aperture texture so
 * artwork placement and zoom match 2D `CroppedArt` (`coveringCrop` inside the
 * 61.5% `.clip` box) pixel-for-pixel across every aspect ratio and crop.
 */
export function computeCroppedPortraitDrawRect(
  iw: number,
  ih: number,
  size: number,
  crop: PortraitCropRect | null | undefined,
): { dx: number; dy: number; drawW: number; drawH: number } {
  const safeW = Math.max(1, iw);
  const safeH = Math.max(1, ih);
  const aspect = safeW / safeH;
  const rawScale = crop?.scale;
  const scale = Math.min(
    MAX_PORTRAIT_ZOOM,
    Math.max(
      MIN_PORTRAIT_ZOOM,
      Number.isFinite(rawScale) ? (rawScale as number) : MIN_PORTRAIT_ZOOM,
    ),
  );
  const drawnW = aspect >= 1 ? scale * aspect : scale;
  const drawnH = aspect >= 1 ? scale : scale / aspect;
  const marginX = 0.5 / drawnW;
  const marginY = 0.5 / drawnH;
  const rawX = crop?.x;
  const rawY = crop?.y;
  const cx = Math.min(
    1 - marginX,
    Math.max(marginX, Number.isFinite(rawX) ? (rawX as number) : 0.5),
  );
  const cy = Math.min(
    1 - marginY,
    Math.max(marginY, Number.isFinite(rawY) ? (rawY as number) : 0.5),
  );

  const clipSize = size * PORTRAIT_3D_CLIP_SCALE;
  const drawW = drawnW * clipSize;
  const drawH = drawnH * clipSize;
  const dx = size * 0.5 - cx * drawW;
  const dy = size * 0.5 - cy * drawH;
  return { dx, dy, drawW, drawH };
}

export function buildCroppedPortraitTexture(
  source: CanvasImageSource,
  crop: PortraitCropRect | null | undefined,
): THREE.CanvasTexture | null {
  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  ctx.fillStyle = "#161b26";
  ctx.fillRect(0, 0, size, size);

  const { width: iw, height: ih } = imageDimensions(source);
  const { dx, dy, drawW, drawH } = computeCroppedPortraitDrawRect(
    iw,
    ih,
    size,
    crop,
  );

  ctx.drawImage(source, dx, dy, drawW, drawH);

  const vig = ctx.createRadialGradient(
    size * 0.5,
    size * 0.5,
    size * 0.36,
    size * 0.5,
    size * 0.5,
    size * 0.52,
  );
  vig.addColorStop(0, "rgba(0,0,0,0)");
  vig.addColorStop(1, "rgba(4,7,14,0.28)");
  ctx.fillStyle = vig;
  ctx.fillRect(0, 0, size, size);

  const tex = new THREE.CanvasTexture(canvas);
  tex.flipY = false;
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 4;
  tex.needsUpdate = true;
  return tex;
}

function portraitTextureCacheKey(
  url: string,
  crop: PortraitCropRect | null | undefined,
): string {
  const x = (crop?.x ?? 0.5).toFixed(4);
  const y = (crop?.y ?? 0.5).toFixed(4);
  const scale = Math.max(1, crop?.scale ?? 1).toFixed(4);
  return `${url}|${x}|${y}|${scale}`;
}

async function acquireCroppedPortraitTexture(
  url: string,
  crop: PortraitCropRect | null | undefined,
): Promise<{ key: string; texture: THREE.CanvasTexture } | null> {
  const key = portraitTextureCacheKey(url, crop);
  const existing = sharedPortraitTexCache.get(key);
  if (existing) {
    existing.refs += 1;
    return { key, texture: existing.texture };
  }
  let pending = sharedPortraitTexPending.get(key);
  if (!pending) {
    pending = loadPortraitImageSource(url)
      .then((source) => (source ? buildCroppedPortraitTexture(source, crop) : null))
      .finally(() => {
        sharedPortraitTexPending.delete(key);
      });
    sharedPortraitTexPending.set(key, pending);
  }
  const tex = await pending;
  if (!tex) return null;
  const raced = sharedPortraitTexCache.get(key);
  if (raced) {
    if (raced.texture !== tex) tex.dispose();
    raced.refs += 1;
    return { key, texture: raced.texture };
  }
  sharedPortraitTexCache.set(key, { texture: tex, refs: 1 });
  return { key, texture: tex };
}

function releaseCroppedPortraitTexture(
  held: { key: string; texture: THREE.CanvasTexture } | null,
): void {
  if (!held) return;
  const entry = sharedPortraitTexCache.get(held.key);
  if (!entry) {
    held.texture.dispose();
    return;
  }
  entry.refs -= 1;
  if (entry.refs <= 0) {
    sharedPortraitTexCache.delete(held.key);
    entry.texture.dispose();
  }
}

/**
 * Interactive 3D WebGL portrait seal powered by the locked 3D seal GLBs and 5-layer sparkling
 * refractive gemstones. Shares one WebGL context across all mounted seals so switching frames
 * or displaying multiple frames simultaneously never hits browser context limits.
 */
export function PortraitSeal3D({
  sealId,
  glbBaseUrl,
  portraitUrl = null,
  portraitCrop = null,
  fallbackImageUrl = null,
  size = 220,
  fitContainer = false,
  interactive = true,
  sway = true,
  hoverTilt = null,
  onReady,
  className,
  ariaLabel,
}: PortraitSeal3DProps) {
  const wrapperRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const visibleRef = useRef(true);
  const sceneRef = useRef<THREE.Scene | null>(null);
  const pivotRef = useRef<THREE.Group | null>(null);
  const entryRef = useRef<SharedRenderEntry | null>(null);
  const apertureMatRef = useRef<THREE.MeshBasicMaterial | null>(null);
  const ownedPortraitTexRef = useRef<{ key: string; texture: THREE.CanvasTexture } | null>(null);
  const ownedMatsRef = useRef<THREE.Material[]>([]);
  const gemRef = useRef<DisposableGemAttachment | null>(null);
  const loadedRef = useRef(false);
  const dirtyRef = useRef(true);
  const interactiveRef = useRef(interactive);
  const swayRef = useRef(sway);
  const onReadyRef = useRef(onReady);
  onReadyRef.current = onReady;
  const externalHoverRef = useRef<{ readonly x: number; readonly y: number } | null>(hoverTilt);
  const sizeRef = useRef(size);

  useEffect(() => {
    interactiveRef.current = interactive;
    swayRef.current = sway;
    dirtyRef.current = true;
    sharedRenderer.wake();
  }, [interactive, sway]);

  useEffect(() => {
    if (
      externalHoverRef.current?.x === hoverTilt?.x &&
      externalHoverRef.current?.y === hoverTilt?.y
    ) {
      return;
    }
    externalHoverRef.current = hoverTilt;
    dirtyRef.current = true;
    sharedRenderer.wake();
  }, [hoverTilt]);

  useEffect(() => {
    if (sizeRef.current === size) return;
    sizeRef.current = size;
    dirtyRef.current = true;
    sharedRenderer.wake();
  }, [size]);

  // Track viewport visibility so offscreen seals skip rendering completely.
  useEffect(() => {
    const el = wrapperRef.current;
    if (!el || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0];
        if (!entry) return;
        const wasVisible = visibleRef.current;
        visibleRef.current = entry.isIntersecting;
        if (entry.isIntersecting && !wasVisible) {
          dirtyRef.current = true;
          if (entryRef.current && loadedRef.current) {
            sharedRenderer.renderEntryNow(entryRef.current);
          }
          sharedRenderer.wake();
        }
      },
      { rootMargin: "120px 120px" },
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  const [ready, setReady] = useState(false);
  const [failed, setFailed] = useState(false);

  const cropX = portraitCrop?.x ?? 0.5;
  const cropY = portraitCrop?.y ?? 0.5;
  const cropScale = portraitCrop?.scale ?? 1;
  const latestPortraitRef = useRef<{ url: string | null; x: number; y: number; scale: number }>({
    url: portraitUrl,
    x: cropX,
    y: cropY,
    scale: cropScale,
  });
  latestPortraitRef.current = {
    url: portraitUrl,
    x: cropX,
    y: cropY,
    scale: cropScale,
  };

  // Mount the per-instance scene and subscribe to the shared WebGL render loop once.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const env = sharedRenderer.getEnvironment();
    const scene = new THREE.Scene();
    addStudioLights(scene, env);
    const camera = new THREE.PerspectiveCamera(CAMERA_FOV_DEG, 1, 0.1, 100);
    camera.position.set(0, 0, CAMERA_Z);
    camera.lookAt(0, 0, 0);

    const pivot = new THREE.Group();
    scene.add(pivot);
    sceneRef.current = scene;
    pivotRef.current = pivot;

    const reducedMotion =
      typeof window !== "undefined" &&
      window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

    let rotY = 0;
    let rotX = REST_ROT_X;
    let hoverTargetY = 0;
    let hoverTargetX = REST_ROT_X;
    let hovering = false;
    let dragging = false;
    let prevX = 0;
    let prevY = 0;
    let elapsed = 0;

    const onDown = (e: PointerEvent) => {
      if (!interactiveRef.current) return;
      dragging = true;
      dirtyRef.current = true;
      sharedRenderer.wake();
      prevX = e.clientX;
      prevY = e.clientY;
      canvas.style.cursor = "grabbing";
      canvas.setPointerCapture(e.pointerId);
    };
    const onMove = (e: PointerEvent) => {
      if (!interactiveRef.current) return;
      if (dragging) {
        rotY = Math.max(-MAX_ROT_Y, Math.min(MAX_ROT_Y, rotY + (e.clientX - prevX) * 0.01));
        rotX = Math.max(-MAX_ROT_X, Math.min(MAX_ROT_X, rotX + (e.clientY - prevY) * 0.008));
        prevX = e.clientX;
        prevY = e.clientY;
        dirtyRef.current = true;
        sharedRenderer.wake();
        return;
      }
      if (reducedMotion) return;
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const nx = ((e.clientX - rect.left) / rect.width) * 2 - 1;
      const ny = ((e.clientY - rect.top) / rect.height) * 2 - 1;
      hovering = true;
      hoverTargetY = Math.max(-0.24, Math.min(0.24, nx * 0.24));
      hoverTargetX = Math.max(-MAX_ROT_X, Math.min(MAX_ROT_X, REST_ROT_X + ny * 0.16));
      dirtyRef.current = true;
      sharedRenderer.wake();
    };
    const onUp = () => {
      dragging = false;
      dirtyRef.current = true;
      sharedRenderer.wake();
      if (interactiveRef.current) canvas.style.cursor = "grab";
    };
    const onLeave = () => {
      hovering = false;
      hoverTargetY = 0;
      hoverTargetX = REST_ROT_X;
      dirtyRef.current = true;
      sharedRenderer.wake();
    };

    canvas.addEventListener("pointerdown", onDown);
    canvas.addEventListener("pointermove", onMove);
    canvas.addEventListener("pointerup", onUp);
    canvas.addEventListener("pointercancel", onUp);
    canvas.addEventListener("pointerleave", onLeave);

    const entry: SharedRenderEntry = {
      scene,
      camera,
      getTargetCanvas: () => canvasRef.current,
      getPixelSize: () => {
        const dpr = Math.min(window.devicePixelRatio || 1, sizeRef.current <= 150 ? 1.5 : 2);
        return Math.max(64, Math.round(sizeRef.current * dpr));
      },
      isLoaded: () => loadedRef.current,
      isVisible: () => visibleRef.current,
      isDragging: () => dragging,
      isAnimating: () => {
        const ext = externalHoverRef.current;
        if (reducedMotion) {
          return Math.abs(rotY) > 0.001 || Math.abs(rotX - REST_ROT_X) > 0.001;
        }
        return (
          swayRef.current ||
          hovering ||
          ext !== null ||
          Math.abs(rotY - hoverTargetY) > 0.001 ||
          Math.abs(rotX - hoverTargetX) > 0.001 ||
          Math.abs(camera.position.z - CAMERA_Z) > 0.002
        );
      },
      consumeDirty: () => {
        if (!dirtyRef.current) return false;
        dirtyRef.current = false;
        return true;
      },
      tick: (dt: number) => {
        elapsed += dt;
        const ext = !reducedMotion ? externalHoverRef.current : null;
        const isPointerHover = hovering || ext !== null;
        const targetY = ext
          ? Math.max(-MAX_ROT_Y, Math.min(MAX_ROT_Y, ext.x * 0.34))
          : hoverTargetY;
        const targetX = ext
          ? Math.max(-MAX_ROT_X, Math.min(MAX_ROT_X, REST_ROT_X + ext.y * 0.24))
          : hoverTargetX;
        const targetZ = isPointerHover && !reducedMotion ? HOVER_CAMERA_Z : CAMERA_Z;
        if (!dragging) {
          const ease = 1 - Math.exp(-dt * (isPointerHover ? 11 : 6));
          rotY += (targetY - rotY) * ease;
          rotX += (targetX - rotX) * ease;
          if (!isPointerHover && Math.abs(rotY - targetY) <= 0.001) rotY = targetY;
          if (!isPointerHover && Math.abs(rotX - targetX) <= 0.001) rotX = targetX;
        }
        const zEase = 1 - Math.exp(-dt * 9);
        camera.position.z += (targetZ - camera.position.z) * zEase;
        if (!isPointerHover && Math.abs(camera.position.z - targetZ) <= 0.002) {
          camera.position.z = targetZ;
        }
        const allowSway = swayRef.current && !reducedMotion && !dragging && !isPointerHover;
        const swayY = allowSway ? Math.sin(elapsed * 0.72) * 0.16 : 0;
        const swayX = allowSway ? Math.sin(elapsed * 0.45) * 0.035 : 0;
        pivot.rotation.y = Math.max(-MAX_ROT_Y, Math.min(MAX_ROT_Y, rotY + swayY));
        pivot.rotation.x = Math.max(-MAX_ROT_X, Math.min(MAX_ROT_X, rotX + swayX));
        if (!reducedMotion) {
          gemRef.current?.update(elapsed);
        }
      },
      lastRenderedAt: 0,
    };
    entryRef.current = entry;

    const ok = sharedRenderer.subscribe(entry);
    if (!ok) {
      setFailed(true);
    }

    return () => {
      sharedRenderer.unsubscribe(entry);
      entryRef.current = null;
      loadedRef.current = false;
      apertureMatRef.current = null;
      sceneRef.current = null;
      pivotRef.current = null;
      canvas.removeEventListener("pointerdown", onDown);
      canvas.removeEventListener("pointermove", onMove);
      canvas.removeEventListener("pointerup", onUp);
      canvas.removeEventListener("pointercancel", onUp);
      canvas.removeEventListener("pointerleave", onLeave);
      gemRef.current?.dispose();
      gemRef.current = null;
      releaseCroppedPortraitTexture(ownedPortraitTexRef.current);
      ownedPortraitTexRef.current = null;
      for (const m of ownedMatsRef.current) m.dispose();
      ownedMatsRef.current = [];
    };
  }, []);

  // Swap the 3D seal mesh in-place when sealId changes without dropping the WebGL context.
  useEffect(() => {
    const pivot = pivotRef.current;
    if (!pivot) return;
    let cancelled = false;
    setFailed(false);

    const normalizedBase = glbBaseUrl.replace(/\/+$/, "");
    const glbUrl = `${normalizedBase}/${sealId}.glb`;
    const currentPortrait = latestPortraitRef.current;

    void Promise.allSettled([
      loadSealTemplate(glbUrl),
      currentPortrait.url
        ? acquireCroppedPortraitTexture(currentPortrait.url, {
            x: currentPortrait.x,
            y: currentPortrait.y,
            scale: currentPortrait.scale,
          })
        : Promise.resolve(null),
    ]).then(async ([templateResult, avatarResult]) => {
      let avatarHeld =
        avatarResult.status === "fulfilled" ? avatarResult.value : null;
      if (
        cancelled ||
        pivotRef.current !== pivot ||
        templateResult.status !== "fulfilled"
      ) {
        releaseCroppedPortraitTexture(avatarHeld);
        if (!cancelled && templateResult.status !== "fulfilled") {
          setFailed(true);
        }
        return;
      }

      // If portraitUrl/crop changed while the GLB was loading, acquire the latest portrait.
      const latest = latestPortraitRef.current;
      const latestKey = latest.url
        ? portraitTextureCacheKey(latest.url, {
            x: latest.x,
            y: latest.y,
            scale: latest.scale,
          })
        : null;
      if ((avatarHeld?.key ?? null) !== latestKey) {
        releaseCroppedPortraitTexture(avatarHeld);
        avatarHeld = latest.url
          ? await acquireCroppedPortraitTexture(latest.url, {
              x: latest.x,
              y: latest.y,
              scale: latest.scale,
            })
          : null;
        if (cancelled || pivotRef.current !== pivot) {
          releaseCroppedPortraitTexture(avatarHeld);
          return;
        }
      }

      const template = templateResult.value;
      const avatarTex = avatarHeld?.texture ?? null;

      // Clean up the previous seal's children, gems, and aperture material atomically.
      while (pivot.children.length > 0) {
        const child = pivot.children[0];
        if (child) pivot.remove(child);
      }
      gemRef.current?.dispose();
      gemRef.current = null;
      for (const m of ownedMatsRef.current) m.dispose();
      ownedMatsRef.current = [];
      releaseCroppedPortraitTexture(ownedPortraitTexRef.current);
      ownedPortraitTexRef.current = avatarHeld;

      const { model, aperture, gems } = createPortraitSealModel(template, sealId, avatarTex);
      apertureMatRef.current = aperture;
      ownedMatsRef.current.push(aperture);
      gemRef.current = gems;
      pivot.add(model);
      loadedRef.current = true;
      dirtyRef.current = true;
      if (entryRef.current && visibleRef.current) {
        sharedRenderer.renderEntryNow(entryRef.current);
      }
      sharedRenderer.wake();
      setReady(true);
      onReadyRef.current?.();
    });

    return () => {
      cancelled = true;
    };
  }, [sealId, glbBaseUrl]);

  // Update the recessed portrait texture in-place when artwork or crop changes.
  useEffect(() => {
    const mat = apertureMatRef.current;
    if (!mat || !ready) return;
    let cancelled = false;

    if (!portraitUrl) {
      if (ownedPortraitTexRef.current === null && mat.map === null) return;
      releaseCroppedPortraitTexture(ownedPortraitTexRef.current);
      ownedPortraitTexRef.current = null;
      mat.map = null;
      mat.color.setHex(0x1b212d);
      mat.needsUpdate = true;
      dirtyRef.current = true;
      if (entryRef.current && visibleRef.current) {
        sharedRenderer.renderEntryNow(entryRef.current);
      }
      return;
    }

    const targetKey = portraitTextureCacheKey(portraitUrl, {
      x: cropX,
      y: cropY,
      scale: cropScale,
    });
    if (ownedPortraitTexRef.current?.key === targetKey && mat.map === ownedPortraitTexRef.current.texture) {
      return;
    }

    void acquireCroppedPortraitTexture(portraitUrl, {
      x: cropX,
      y: cropY,
      scale: cropScale,
    }).then((nextHeld) => {
      if (cancelled || apertureMatRef.current !== mat) {
        releaseCroppedPortraitTexture(nextHeld);
        return;
      }
      const nextTex = nextHeld?.texture ?? null;
      releaseCroppedPortraitTexture(ownedPortraitTexRef.current);
      ownedPortraitTexRef.current = nextHeld;
      mat.map = nextTex;
      mat.color.setHex(nextTex ? 0xffffff : 0x1b212d);
      mat.needsUpdate = true;
      dirtyRef.current = true;
      if (entryRef.current && visibleRef.current) {
        sharedRenderer.renderEntryNow(entryRef.current);
      }
    });

    return () => {
      cancelled = true;
    };
  }, [portraitUrl, cropX, cropY, cropScale, ready]);

  return (
    <div
      ref={wrapperRef}
      className={className}
      role="img"
      aria-label={ariaLabel}
      style={{
        width: fitContainer ? "100%" : size,
        height: fitContainer ? "100%" : size,
        position: "relative",
        display: "inline-block",
        pointerEvents: interactive ? "auto" : "none",
      }}
    >
      <canvas
        ref={canvasRef}
        style={{
          width: "100%",
          height: "100%",
          display: "block",
          cursor: interactive ? "grab" : "inherit",
          touchAction: interactive ? "none" : "auto",
          pointerEvents: interactive ? "auto" : "none",
          opacity: ready && !failed ? 1 : 0,
          transition: "opacity 160ms ease-out",
        }}
      />
      {failed && fallbackImageUrl ? (
        <img
          src={fallbackImageUrl}
          alt=""
          aria-hidden="true"
          style={{
            position: "absolute",
            inset: 0,
            width: "100%",
            height: "100%",
            objectFit: "contain",
            pointerEvents: "none",
          }}
        />
      ) : null}
    </div>
  );
}
