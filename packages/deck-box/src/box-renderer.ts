import * as THREE from "three";
import { bakeRoom, type RoomLight } from "./room-lighting";
import { sharedWebGLStudio } from "@spellwake/stage-3d";

/**
 * A box's own visible canvas. The page's one WebGL renderer draws the box's
 * scene and the result is copied here, so every box shares one context, one
 * lighting environment and one set of compiled shader programs.
 */
export type BoxSurface = {
  readonly canvas: HTMLCanvasElement;
  /** Size in CSS pixels; the drawing buffer follows the surface's pixel ratio. */
  setSize: (width: number, height: number) => void;
  /** Link this box's shaders without blocking the first visible frame. */
  prepare: (scene: THREE.Scene, camera: THREE.Camera, uploads: readonly THREE.Texture[]) => Promise<void>;
  /** Draw the scene now and show it. The scene's environment is the shared room. */
  render: (scene: THREE.Scene, camera: THREE.Camera) => void;
  dispose: () => void;
};

type Surface = {
  /** Draws the box again after the shared context has been restored. */
  redraw: () => void;
};

type SharedRenderer = {
  renderer: THREE.WebGLRenderer;
  environment: THREE.Texture;
  surfaces: Set<Surface>;
};

let shared: SharedRenderer | undefined;
let pendingRoom: Promise<THREE.DataTexture | null> | undefined;

/** Prepare lighting once while the shared leather inputs download. */
export function prepareBoxRoom(): Promise<THREE.DataTexture | null> {
  pendingRoom ??= loadRoom().catch((error: unknown) => {
    console.error("Deck lighting worker unavailable.", error);
    return null;
  });
  return pendingRoom;
}

async function loadRoom(): Promise<THREE.DataTexture | null> {
  if (typeof OffscreenCanvas === "undefined" || typeof Worker === "undefined") return null;
  const worker = new Worker(new URL("./room-worker.ts", import.meta.url), { type: "module" });
  try {
    const { pixels, width, height, mapping } = await new Promise<RoomLight>((resolve, reject) => {
      worker.onmessage = ({ data }: MessageEvent<RoomLight>) => resolve(data);
      worker.onerror = reject;
      worker.onmessageerror = reject;
    });
    const texture = new THREE.DataTexture(pixels, width, height, THREE.RGBAFormat, THREE.HalfFloatType);
    texture.mapping = mapping;
    texture.minFilter = texture.magFilter = THREE.LinearFilter;
    texture.colorSpace = THREE.LinearSRGBColorSpace;
    texture.needsUpdate = true;
    return texture;
  } finally {
    worker.terminate();
  }
}

/**
 * The renderer lives for the page: it holds no box's resources, and keeping
 * it spares the next arrival a new context and environment. A failed
 * creation throws to the box and is tried again by the next one.
 */
function sharedRenderer(room: THREE.DataTexture | null): SharedRenderer {
  if (shared) return shared;
  const renderer = sharedWebGLStudio.getRenderer();
  if (!renderer) {
    throw new Error("Shared WebGL studio renderer unavailable.");
  }
  renderer.shadowMap.type = THREE.PCFShadowMap;
  const state: SharedRenderer = {
    renderer,
    environment: room ?? bakeRoom(renderer).texture,
    surfaces: new Set(),
  };
  // Three.js rebuilds its own state first; the environment's pixels were lost
  // with the context, so it is captured again and every box redrawn.
  renderer.domElement.addEventListener("webglcontextrestored", () => {
    if (!room) state.environment = bakeRoom(renderer).texture;
    for (const surface of state.surfaces) surface.redraw();
  });
  shared = state;
  return state;
}

/**
 * Create a box's visible canvas, drawn by the shared renderer.
 *
 * @throws When WebGL or a 2D canvas context is unavailable.
 */
export async function createBoxSurface(
  pixelRatio: number,
  redraw: () => void,
  signal?: AbortSignal,
): Promise<BoxSurface> {
  const room = await prepareBoxRoom();
  signal?.throwIfAborted();
  const state = sharedRenderer(room);
  const canvas = document.createElement("canvas");
  canvas.style.display = "block";
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Canvas drawing is unavailable.");
  const surface: Surface = { redraw };
  state.surfaces.add(surface);
  let disposed = false;
  return {
    canvas,
    async prepare(scene, camera, uploads) {
      const { renderer } = state;
      scene.environment = state.environment;
      const shadows = renderer.shadowMap.enabled;
      renderer.shadowMap.enabled = true;
      let linking;
      try {
        linking = renderer.compileAsync(scene, camera);
      } finally {
        renderer.shadowMap.enabled = shadows;
      }
      await linking;
      // Keep a cold box's texture transfers out of the first visible draw.
      let started = performance.now();
      for (const texture of uploads) {
        if (disposed || renderer.getContext().isContextLost()) return;
        renderer.initTexture(texture);
        if (performance.now() - started > 8) {
          await new Promise<void>((resolve) => setTimeout(resolve, 0));
          started = performance.now();
        }
      }
    },
    setSize(width, height) {
      if (disposed) return;
      canvas.width = Math.floor(width * pixelRatio);
      canvas.height = Math.floor(height * pixelRatio);
      canvas.style.width = `${width}px`;
      canvas.style.height = `${height}px`;
    },
    render(scene, camera) {
      const { renderer } = state;
      if (disposed || !canvas.width || !canvas.height) return;
      // A lost context draws nothing; the box keeps its last picture until restored.
      if (renderer.getContext().isContextLost()) return;
      const vp = sharedWebGLStudio.prepareViewport(canvas.width, canvas.height);
      if (!vp) return;
      scene.environment = state.environment;
      vp.renderer.toneMappingExposure = 0.9;
      vp.renderer.shadowMap.enabled = true;
      try {
        vp.renderer.render(scene, camera);
      } finally {
        vp.renderer.shadowMap.enabled = false;
      }
      // Copied in the same task, before the drawing buffer can be presented.
      context.clearRect(0, 0, canvas.width, canvas.height);
      context.drawImage(
        vp.renderer.domElement,
        0,
        vp.srcY,
        vp.pixelW,
        vp.pixelH,
        0,
        0,
        canvas.width,
        canvas.height,
      );
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      state.surfaces.delete(surface);
      canvas.remove();
    },
  };
}
