import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  light as configurePackStudioLight,
  studioEnvironment as getPackStudioEnvironment,
} from "@spellwake/booster-pack/three";
import {
  DEFAULT_PRODUCT_SKIN,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";
import { buildSealedProductModel } from "./product-geometry";

/**
 * Configure Pack Architecture v3's calibrated PMREM softbox HDR studio environment & lights
 * so sealed boxes, glossy acetate windows, brushed foil titles, and nested Pack v3 boosters
 * share the exact same rich lighting language.
 */
export function configureProductStudioLights(
  scene: THREE.Scene,
  renderer?: THREE.WebGLRenderer,
): THREE.Texture | null {
  if (renderer) {
    return configurePackStudioLight(scene, renderer);
  }
  const hemi = new THREE.HemisphereLight(0xdce8ff, 0x1e222c, 0.65);
  scene.add(hemi);
  const key = new THREE.DirectionalLight(0xfff1dc, 1.85);
  key.position.set(-2.6, 3.8, 5.2);
  scene.add(key);
  const fill = new THREE.DirectionalLight(0x8cb8ff, 1.0);
  fill.position.set(4.5, 1.6, 3.8);
  scene.add(fill);
  const rim = new THREE.DirectionalLight(0xf6d5a3, 1.35);
  rim.position.set(0.2, 3.6, -4.5);
  scene.add(rim);
  return null;
}

/**
 * Return the cached PMREM softbox studio environment texture without adding lights,
 * safe to call on `webglcontextrestored` for already-lit scenes.
 */
export function getProductStudioEnvironment(
  renderer: THREE.WebGLRenderer,
): THREE.Texture {
  return getPackStudioEnvironment(renderer);
}

type ProductStudio = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  environment: THREE.Texture | null;
};

export type RenderSealedProductStillOptions = {
  /** Aborts a queued or in-flight still render when its tile unmounts or navigates away. */
  readonly signal?: AbortSignal | undefined;
  /** Above-the-fold eager stills jump ahead of below-the-fold scroll queue items. */
  readonly priority?: "high" | "normal" | undefined;
};

type QueuedStillJob = {
  readonly kind: SealedProductModelKind;
  readonly skin: SealedProductSkin;
  readonly openProgress: number;
  readonly sizePx: number;
  readonly signal: AbortSignal | undefined;
  readonly resolve: (bitmap: ImageBitmap) => void;
  readonly reject: (error: unknown) => void;
  cancelled: boolean;
  onAbort?: () => void;
};

let studio: ProductStudio | null = null;
const contextBoundRenderers = new WeakSet<THREE.WebGLRenderer>();
const highPriorityQueue: QueuedStillJob[] = [];
const normalPriorityQueue: QueuedStillJob[] = [];
const MAX_CONCURRENT_HYDRATE = 4;
let activeHydrations = 0;
let renderChain: Promise<void> = Promise.resolve();
let releaseTimer: ReturnType<typeof setTimeout> | null = null;
const RELEASE_AFTER_MS = 12_000;

function abortError(): Error {
  return typeof DOMException !== "undefined"
    ? new DOMException("Sealed product still render aborted.", "AbortError")
    : new Error("Sealed product still render aborted.");
}

function openStudio(): ProductStudio {
  const renderer = sharedWebGLStudio.getRenderer();
  if (!renderer || renderer.getContext().isContextLost()) {
    studio = null;
    throw new Error("Shared WebGL studio renderer unavailable.");
  }
  if (studio && studio.renderer === renderer) return studio;

  if (!contextBoundRenderers.has(renderer)) {
    contextBoundRenderers.add(renderer);
    renderer.domElement.addEventListener("webglcontextlost", () => {
      studio = null;
    });
  }

  const scene = new THREE.Scene();
  const environment = configureProductStudioLights(scene, renderer);

  const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 28);
  camera.position.set(0.6, 0.52, 4.35);
  camera.lookAt(0, 0, 0);

  studio = { renderer, scene, camera, environment };
  return studio;
}

function closeStudio(): void {
  if (
    !studio ||
    activeHydrations > 0 ||
    highPriorityQueue.length > 0 ||
    normalPriorityQueue.length > 0
  ) {
    return;
  }
  // Environment texture is cached per WebGLRenderer inside pack-model.ts.
  studio = null;
}

function scheduleStudioRelease(): void {
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
    releaseTimer = null;
  }
  if (
    activeHydrations > 0 ||
    highPriorityQueue.length > 0 ||
    normalPriorityQueue.length > 0
  ) {
    return;
  }
  releaseTimer = setTimeout(() => {
    releaseTimer = null;
    closeStudio();
  }, RELEASE_AFTER_MS);
}

function raceWithAbort<T>(
  promise: Promise<T>,
  signal?: AbortSignal,
): Promise<T> {
  if (!signal) return promise;
  if (signal.aborted) return Promise.reject(abortError());
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => reject(abortError());
    signal.addEventListener("abort", onAbort, { once: true });
    promise.then(
      (value) => {
        signal.removeEventListener("abort", onAbort);
        resolve(value);
      },
      (error) => {
        signal.removeEventListener("abort", onAbort);
        reject(error);
      },
    );
  });
}

function yieldStillFrame(signal?: AbortSignal): Promise<void> {
  return new Promise<void>((resolve) => {
    if (signal?.aborted) {
      resolve();
      return;
    }
    const isHidden =
      typeof document !== "undefined" && document.hidden === true;
    let rafId: number | null = null;
    let timerId: ReturnType<typeof setTimeout> | null = null;
    const done = () => {
      signal?.removeEventListener("abort", onYieldAbort);
      resolve();
    };
    const onYieldAbort = () => {
      if (rafId !== null && typeof cancelAnimationFrame === "function") {
        cancelAnimationFrame(rafId);
      }
      if (timerId !== null) clearTimeout(timerId);
      done();
    };
    signal?.addEventListener("abort", onYieldAbort, { once: true });
    if (!isHidden && typeof requestAnimationFrame === "function") {
      rafId = requestAnimationFrame(done);
    } else {
      timerId = setTimeout(done, 0);
    }
  });
}

function runSerializedWebGLDraw<T>(
  signal: AbortSignal | undefined,
  draw: () => Promise<T>,
): Promise<T> {
  const next = renderChain.then(async () => {
    await yieldStillFrame(signal);
    if (signal?.aborted) throw abortError();
    return draw();
  });
  renderChain = next.then(
    () => undefined,
    () => undefined,
  );
  return next;
}

/** Show the printed lid on a flat case and the spine on the thicker carton. */
export function productRestAngles(kind: SealedProductModelKind, still = false): [number, number] {
  if (kind === "secret_lair_bundle_box") return [0.63, -0.32];
  if (kind === "modern_tournament_pack") return [0.23, -0.47];
  if (!still) return [0.08, -0.32];
  return kind === "booster_pack" ? [0.04, -0.18] : [0.1, -0.34];
}

async function drawProductStill(
  kind: SealedProductModelKind,
  skin: SealedProductSkin,
  openProgress: number,
  sizePx: number,
  signal?: AbortSignal,
): Promise<ImageBitmap> {
  if (signal?.aborted) throw abortError();
  const safeSize = Math.max(32, Math.min(1024, Math.round(sizePx)));

  const effectiveSkin: SealedProductSkin =
    safeSize <= 320 && openProgress === 0
      ? { ...skin, thumbnailMode: true }
      : skin;
  const product = buildSealedProductModel(kind, effectiveSkin);
  try {
    // Hydrate GLB & Scryfall textures concurrently across up to 4 workers;
    // only serialize the ~2ms shared WebGL draw + bitmap capture below.
    await raceWithAbort(product.ready, signal);
    if (signal?.aborted) throw abortError();
    if (product.group.children.length === 0) {
      throw new Error(`Sealed product ${kind} mounted empty geometry.`);
    }
    return await runSerializedWebGLDraw(signal, async () => {
      const initialStudio = openStudio();
      const { renderer, scene, camera } = initialStudio;
      camera.aspect = 1;
      camera.updateProjectionMatrix();
      product.setOpenProgress(openProgress);
      const [pitch, yaw] = productRestAngles(kind, true);
      product.group.rotation.set(pitch, yaw, 0);
      frameProduct(product.group, camera);
      scene.add(product.group);
      try {
        if (typeof renderer.compileAsync === "function") {
          await raceWithAbort(renderer.compileAsync(scene, camera), signal);
          if (signal?.aborted) throw abortError();
        }
        // Abort cleanly if the studio/context was invalidated while compileAsync waited.
        if (studio !== initialStudio || renderer.getContext().isContextLost()) {
          throw new Error("WebGL context invalidated during still compile.");
        }
        const drawVp = sharedWebGLStudio.prepareViewport(safeSize, safeSize);
        if (!drawVp || drawVp.renderer.getContext().isContextLost()) {
          throw new Error("Shared WebGL studio renderer unavailable.");
        }
        drawVp.renderer.toneMappingExposure = 1.08;
        drawVp.renderer.render(scene, camera);
        if (signal?.aborted) throw abortError();
        if (drawVp.renderer.getContext().isContextLost()) {
          throw new Error("WebGL context lost during still render.");
        }
        return await sharedWebGLStudio.captureRegionBitmap(
          drawVp.pixelW,
          drawVp.pixelH,
          drawVp.srcY,
        );
      } finally {
        scene.remove(product.group);
      }
    });
  } finally {
    product.dispose();
  }
}

function nextQueuedJob(): QueuedStillJob | undefined {
  while (highPriorityQueue.length > 0) {
    const job = highPriorityQueue.shift()!;
    if (!job.cancelled && !job.signal?.aborted) return job;
  }
  while (normalPriorityQueue.length > 0) {
    const job = normalPriorityQueue.shift()!;
    if (!job.cancelled && !job.signal?.aborted) return job;
  }
  return undefined;
}

function drainStillQueue(): void {
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
    releaseTimer = null;
  }
  while (activeHydrations < MAX_CONCURRENT_HYDRATE) {
    const job = nextQueuedJob();
    if (!job) break;
    activeHydrations += 1;
    void (async () => {
      try {
        if (job.cancelled || job.signal?.aborted) {
          throw abortError();
        }
        const bitmap = await drawProductStill(
          job.kind,
          job.skin,
          job.openProgress,
          job.sizePx,
          job.signal,
        );
        if (job.onAbort && job.signal) {
          job.signal.removeEventListener("abort", job.onAbort);
        }
        if (job.cancelled || job.signal?.aborted) {
          bitmap.close();
          job.reject(abortError());
        } else {
          job.resolve(bitmap);
        }
      } catch (err) {
        if (job.onAbort && job.signal) {
          job.signal.removeEventListener("abort", job.onAbort);
        }
        job.reject(err);
      } finally {
        activeHydrations -= 1;
        drainStillQueue();
        scheduleStudioRelease();
      }
    })();
  }
}

export function renderSealedProductStill(
  kind: SealedProductModelKind,
  skin: SealedProductSkin = DEFAULT_PRODUCT_SKIN,
  openProgress = 0,
  sizePx = 256,
  options?: RenderSealedProductStillOptions,
): Promise<ImageBitmap> {
  const signal = options?.signal;
  if (signal?.aborted) {
    return Promise.reject(abortError());
  }
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
    releaseTimer = null;
  }
  return new Promise<ImageBitmap>((resolve, reject) => {
    const queue =
      options?.priority === "high" ? highPriorityQueue : normalPriorityQueue;
    const job: QueuedStillJob = {
      kind,
      skin,
      openProgress,
      sizePx,
      signal,
      resolve,
      reject,
      cancelled: false,
    };
    if (signal) {
      const onAbort = () => {
        if (job.cancelled) return;
        job.cancelled = true;
        const idx = queue.indexOf(job);
        if (idx !== -1) {
          queue.splice(idx, 1);
          reject(abortError());
          scheduleStudioRelease();
        }
      };
      job.onAbort = onAbort;
      signal.addEventListener("abort", onAbort, { once: true });
    }
    queue.push(job);
    void drainStillQueue();
  });
}

/** Project each visible part at its actual depth. Reframe for every opening pose. */
export function frameProduct(
  root: THREE.Object3D,
  camera: THREE.PerspectiveCamera,
) {
  root.updateMatrixWorld(true);
  const bounds = new THREE.Box3(),
    box = new THREE.Box3(),
    centre = new THREE.Vector3();
  const boxes: THREE.Box3[] = [];
  root.traverseVisible((part) => {
    if (!(part instanceof THREE.Mesh) || part.material.visible === false)
      return;
    if (!part.geometry.boundingBox) part.geometry.computeBoundingBox();
    box.copy(part.geometry.boundingBox).applyMatrix4(part.matrixWorld);
    bounds.union(box);
    boxes.push(box.clone());
  });
  if (bounds.isEmpty()) return;
  bounds.getCenter(centre);
  const tangent = Math.tan((camera.fov * Math.PI) / 360) * 0.88;
  let dist = 0;
  for (const b of boxes) {
    const width =
      Math.max(centre.x - b.min.x, b.max.x - centre.x) / camera.aspect;
    const height = Math.max(centre.y - b.min.y, b.max.y - centre.y);
    dist = Math.max(
      dist,
      b.max.z - centre.z + Math.max(width, height) / tangent,
    );
  }
  camera.position.copy(centre);
  camera.position.z += dist;
  camera.lookAt(centre);
}
