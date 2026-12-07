import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import { light as configurePackStudioLight } from "@spellwake/booster-pack/three";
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

type ProductStudio = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  environment: THREE.Texture | null;
};

let studio: ProductStudio | null = null;
let queue: Promise<unknown> = Promise.resolve();
let pending = 0;
let releaseTimer: ReturnType<typeof setTimeout> | null = null;
const RELEASE_AFTER_MS = 4000;

function openStudio(): ProductStudio {
  if (studio) return studio;
  const renderer = sharedWebGLStudio.getRenderer();
  if (!renderer) {
    throw new Error("Shared WebGL studio renderer unavailable.");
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
  if (!studio || pending > 0) return;
  studio.environment?.dispose();
  studio = null;
}

async function drawProductStill(
  kind: SealedProductModelKind,
  skin: SealedProductSkin,
  openProgress: number,
  sizePx: number,
): Promise<ImageBitmap> {
  const { renderer, scene, camera } = openStudio();
  const safeSize = Math.max(32, Math.min(1024, Math.round(sizePx)));
  const isBoosterPack = kind === "booster_pack";
  const product = buildSealedProductModel(kind, skin);
  try {
    await product.ready;
    // Configure the shared WebGL renderer *after* async texture/GLB loading so
    // interleaved live RAF renders (e.g. non-square viewports or higher DPR)
    // cannot leave a mismatched buffer size or aspect ratio on the snapshot.
    renderer.setPixelRatio(1);
    renderer.setSize(safeSize, safeSize, false);
    renderer.setViewport(0, 0, safeSize, safeSize);
    renderer.setScissorTest(false);
    renderer.toneMappingExposure = 1.08;
    renderer.setClearColor(0x000000, 0);
    camera.aspect = 1;
    camera.updateProjectionMatrix();
    camera.position.set(
      isBoosterPack ? 0.38 : 0.6,
      isBoosterPack ? 0.3 : 0.52,
      isBoosterPack ? 3.15 : 4.35,
    );
    camera.lookAt(0, 0, 0);
    product.setOpenProgress(openProgress);
    product.group.rotation.set(
      kind === "booster_pack" ? 0.04 : 0.1,
      kind === "booster_pack" ? -0.18 : -0.34,
      0,
    );
    scene.add(product.group);
    renderer.render(scene, camera);
    return await createImageBitmap(renderer.domElement);
  } finally {
    scene.remove(product.group);
    product.dispose();
  }
}

export function renderSealedProductStill(
  kind: SealedProductModelKind,
  skin: SealedProductSkin = DEFAULT_PRODUCT_SKIN,
  openProgress = 0,
  sizePx = 256,
): Promise<ImageBitmap> {
  pending += 1;
  if (releaseTimer !== null) {
    clearTimeout(releaseTimer);
    releaseTimer = null;
  }
  const run = queue.then(async () => {
    // Yield one animation frame between queued offscreen WebGL renders so
    // scrolling and pointer interactions stay 60fps with zero main-thread stutter.
    await new Promise<void>((resolve) => {
      if (typeof requestAnimationFrame === "function") {
        requestAnimationFrame(() => resolve());
      } else {
        setTimeout(resolve, 16);
      }
    });
    return drawProductStill(kind, skin, openProgress, sizePx);
  });
  queue = run.then(
    () => undefined,
    () => undefined,
  );
  return run.finally(() => {
    pending -= 1;
    if (pending === 0) {
      releaseTimer = setTimeout(() => {
        releaseTimer = null;
        closeStudio();
      }, RELEASE_AFTER_MS);
    }
  });
}
