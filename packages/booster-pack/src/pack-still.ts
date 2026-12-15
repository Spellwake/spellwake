import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import { createBakedPackInstance } from "./baked-pack";
import { PACK } from "./pack-geometry";
import { light } from "./pack-model";
import type { PackPrint } from "./pack-print";

/**
 * Still images of sealed packs for the library, rendered from the same
 * model, foil and studio as the opening, so the pack on the shelf is the
 * pack that lifts off it. One offscreen renderer serves every still in
 * turn and is released once the queue has been quiet for a moment.
 */

type Studio = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.OrthographicCamera;
  environment: THREE.Texture;
};

let studio: Studio | null = null;
const contextBoundRenderers = new WeakSet<THREE.WebGLRenderer>();
let queue: Promise<unknown> = Promise.resolve();
let pending = 0;
let release = 0;
const RELEASE_AFTER_MS = 4000;

function open(): Studio {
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
  const environment = light(scene, renderer);
  // Straight on and edge to edge: the image is exactly the wrapper.
  // The baked wrapper extends slightly past the nominal paper height.
  const halfHeight = Math.max(PACK.height / 2, 0.90);
  const camera = new THREE.OrthographicCamera(
    -PACK.width / 2,
    PACK.width / 2,
    halfHeight,
    -halfHeight,
    0.1,
    10,
  );
  camera.position.z = 5;
  studio = { renderer, scene, camera, environment };
  return studio;
}

function close(): void {
  if (!studio || pending > 0) return;
  // Environment texture is cached per WebGLRenderer inside pack-model.ts.
  studio = null;
}

async function draw(print: PackPrint, width: number): Promise<ImageBitmap> {
  const initial = open();
  const height = Math.round((width * PACK.height) / PACK.width);
  const baked = await createBakedPackInstance(print, {
    anisotropy: Math.min(8, initial.renderer.capabilities.getMaxAnisotropy()),
    resolution: 1024,
  });
  let addedToScene: THREE.Scene | null = null;
  try {
    const activeStudio = open();
    const { renderer, scene, camera } = activeStudio;
    scene.add(baked.group);
    addedToScene = scene;
    if (typeof renderer.compileAsync === "function") {
      await renderer.compileAsync(scene, camera);
    }
    if (studio !== activeStudio || renderer.getContext().isContextLost()) {
      throw new Error("WebGL context invalidated during pack still compile.");
    }
    const vp = sharedWebGLStudio.prepareViewport(width, height);
    if (!vp || vp.renderer.getContext().isContextLost()) {
      throw new Error("Shared WebGL studio renderer unavailable.");
    }
    vp.renderer.toneMappingExposure = 0.98;
    vp.renderer.render(scene, camera);
    // Pixels straight from the render, never encoded as an image file.
    return await sharedWebGLStudio.captureRegionBitmap(
      vp.pixelW,
      vp.pixelH,
      vp.srcY,
    );
  } finally {
    addedToScene?.remove(baked.group);
    baked.dispose();
  }
}

/**
 * Render a sealed pack, face on, `width` pixels wide (its height follows
 * the wrapper's proportions), for drawing into a page canvas.
 */
export function packStill(
  print: PackPrint,
  width: number,
): Promise<ImageBitmap> {
  pending += 1;
  window.clearTimeout(release);
  const result = queue
    .catch(() => undefined)
    // Yield between stills so a full library never holds the main thread.
    .then(() => new Promise((done) => setTimeout(done, 0)))
    .then(() => draw(print, width))
    .finally(() => {
      pending -= 1;
      if (pending === 0) release = window.setTimeout(close, RELEASE_AFTER_MS);
    });
  queue = result;
  return result;
}
