import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { createBoxSurface } from "./box-renderer";
import {
  CLASSIC_GOLD_COLOR,
  createShowcaseLidTexture,
  extractArtPalette,
  type CubeTrimMode,
} from "./cube-art-palette";

const MODEL_SCALE = 3.4;
/** Subtle partial telescoping lid slip on hover (24mm in GLB local units). */
const LID_SLIP_LIFT_LOCAL = 0.024;
const CAMERA_YAW = -0.46;
const CAMERA_PITCH = 0.42;
const BASE_CAMERA_DISTANCE = 1.62;

export type CubeBoxMotion = {
  setFaceArt: (faceArtUrl: string | null) => void;
  setTrimMode: (mode: CubeTrimMode) => void;
  setOpen: (open: boolean) => void;
  dispose: () => void;
};

type CachedArtSource = {
  bitmap: ImageBitmap;
  width: number;
  height: number;
};

const modelCache = new Map<string, Promise<THREE.Object3D>>();

function loadSharedCubeModel(url: string): Promise<THREE.Object3D> {
  let pending = modelCache.get(url);
  if (!pending) {
    pending = new GLTFLoader().loadAsync(url).then((gltf) => {
      gltf.scene.updateMatrixWorld(true);
      gltf.scene.traverse((object) => {
        if (!(object instanceof THREE.Mesh)) return;
        object.castShadow = true;
        object.receiveShadow = true;
        object.geometry.userData.sharedModel = true;
      });
      return gltf.scene;
    });
    pending.catch(() => modelCache.delete(url));
    modelCache.set(url, pending);
  }
  return pending;
}

/** Eagerly downloads and prepares the shared Fat Pack Cube GLB model. */
export async function preloadCubeBoxModel(modelUrl: string): Promise<void> {
  await loadSharedCubeModel(modelUrl);
}

/**
 * Clones the shared cube scene graph while giving each instance its own
 * cloned materials so dynamic artwork and trim colors stay isolated per cube.
 */
function cloneCubeInstance(baseModel: THREE.Object3D): THREE.Object3D {
  const clone = baseModel.clone(true);
  clone.traverse((object) => {
    if (!(object instanceof THREE.Mesh)) return;
    if (Array.isArray(object.material)) {
      object.material = object.material.map((material) => material.clone());
    } else if (object.material) {
      object.material = object.material.clone();
    }
  });
  return clone;
}

/** Fetches external card artwork via CORS into an ImageBitmap so WebGL textures never taint. */
async function loadArtBitmap(
  url: string,
  signal?: AbortSignal,
): Promise<CachedArtSource | null> {
  try {
    const response = await fetch(url, {
      mode: "cors",
      credentials: "omit",
      signal: signal ?? null,
    });
    if (!response.ok) return null;
    const blob = await response.blob();
    signal?.throwIfAborted();
    const bitmap = await createImageBitmap(blob);
    return { bitmap, width: bitmap.width, height: bitmap.height };
  } catch (error) {
    if (signal?.aborted) return null;
    console.warn("Unable to load cube showcase artwork:", url, error);
    return null;
  }
}

/**
 * Mounts the Fat Pack-style 3D Cube Storage Box on the shared WebGL renderer,
 * with subtle +24mm hover lid slip-lift, dynamic 2:1 showcase lid artwork,
 * and artwork-sampled metallic trim.
 */
export async function mountCubeBoxMotion(
  host: HTMLElement,
  modelUrl: string,
  options: {
    faceArt?: string | null;
    trimMode?: CubeTrimMode;
    signal?: AbortSignal;
  } = {},
): Promise<CubeBoxMotion> {
  options.signal?.throwIfAborted();

  const surface = createBoxSurface(
    Math.min(window.devicePixelRatio, 1.5),
    () => draw(),
  );
  const canvas = surface.canvas;
  canvas.setAttribute("aria-label", "Animated 3D cube storage box");
  canvas.setAttribute("role", "img");
  canvas.style.touchAction = "pan-y";
  host.append(canvas);

  const scene = new THREE.Scene();
  scene.environmentIntensity = 0.92;

  const camera = new THREE.PerspectiveCamera(34, 1, 0.02, 40);

  // Studio 3-point rig matched to the approved Fat Pack Cube showcase.
  const key = new THREE.DirectionalLight(0xfff4e4, 2.55);
  key.position.set(-2.4, 3.2, 3.0);
  key.castShadow = true;
  key.shadow.mapSize.set(1024, 1024);
  key.shadow.camera.left = -1.6;
  key.shadow.camera.right = 1.6;
  key.shadow.camera.top = 1.6;
  key.shadow.camera.bottom = -1.6;
  key.shadow.normalBias = 0.012;
  scene.add(key);

  const fill = new THREE.DirectionalLight(0xc8deff, 1.45);
  fill.position.set(2.8, 2.0, 2.4);
  scene.add(fill);

  const rim = new THREE.DirectionalLight(0xffe0aa, 1.9);
  rim.position.set(0.0, 3.2, -3.2);
  scene.add(rim);

  const ground = new THREE.Mesh(
    new THREE.PlaneGeometry(16, 16),
    new THREE.ShadowMaterial({ opacity: 0.28 }),
  );
  ground.rotation.x = -Math.PI / 2;
  ground.position.y = -0.002;
  ground.receiveShadow = true;
  scene.add(ground);

  let disposed = false;
  let lidNode: THREE.Object3D | null = null;
  let lidRestY = 0;
  let baseTargetY = 0.19;
  let framingScale = 1;

  const lidArtMaterials: THREE.MeshStandardMaterial[] = [];
  const defaultLidMaps = new Map<
    THREE.MeshStandardMaterial,
    THREE.Texture | null
  >();
  const trimMaterials: THREE.MeshStandardMaterial[] = [];
  let activeDynamicTexture: THREE.CanvasTexture | null = null;

  let activeFaceArt: string | null = options.faceArt ?? null;
  let activeTrimMode: CubeTrimMode = options.trimMode ?? "sampled";
  let artAbort: AbortController | null = null;
  let artRequestId = 0;

  let wantOpen = false;
  let liftProgress = 0;
  let animationFrame = 0;
  let drawFrame = 0;
  let previousTime = 0;
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  const updateCamera = (): void => {
    const dist = BASE_CAMERA_DISTANCE * framingScale;
    const cy = baseTargetY + 0.015 * liftProgress;
    camera.position.set(
      Math.sin(CAMERA_YAW) * Math.cos(CAMERA_PITCH) * dist,
      cy + Math.sin(CAMERA_PITCH) * dist,
      Math.cos(CAMERA_YAW) * Math.cos(CAMERA_PITCH) * dist,
    );
    camera.lookAt(0, cy, 0);
  };

  const draw = (): void => {
    if (disposed || drawFrame) return;
    drawFrame = requestAnimationFrame(() => {
      drawFrame = 0;
      if (!disposed) {
        updateCamera();
        surface.render(scene, camera);
      }
    });
  };

  const applyPose = (scheduleDraw = true): void => {
    if (disposed) return;
    if (lidNode) {
      lidNode.position.y = lidRestY + LID_SLIP_LIFT_LOCAL * liftProgress;
    }
    host.dataset.openProgress = liftProgress.toFixed(4);
    if (scheduleDraw) draw();
  };

  const animate = (now: number): void => {
    animationFrame = 0;
    if (disposed) return;
    const target = wantOpen ? 1 : 0;
    const elapsed = Math.min((now - previousTime) / 1000, 0.05);
    previousTime = now;
    const alpha = 1 - Math.exp(-8.0 * elapsed);
    liftProgress = THREE.MathUtils.lerp(liftProgress, target, alpha);
    if (Math.abs(liftProgress - target) < 0.001) {
      liftProgress = target;
    }
    applyPose(false);
    updateCamera();
    surface.render(scene, camera);
    if (liftProgress !== target) {
      animationFrame = requestAnimationFrame(animate);
    }
  };

  const scheduleTransition = (): void => {
    if (disposed || document.hidden) return;
    if (reducedMotion.matches) {
      cancelAnimationFrame(animationFrame);
      animationFrame = 0;
      liftProgress = wantOpen ? 1 : 0;
      applyPose(true);
    } else if (!animationFrame) {
      previousTime = performance.now();
      animationFrame = requestAnimationFrame(animate);
    }
  };

  const applyTrimColor = (color: THREE.Color): void => {
    for (const material of trimMaterials) {
      material.color.copy(color);
      material.metalness = 0.92;
      material.roughness = 0.18;
      material.needsUpdate = true;
    }
  };

  const restoreDefaultArt = (): void => {
    const gold = new THREE.Color(CLASSIC_GOLD_COLOR);
    applyTrimColor(gold);
    for (const material of lidArtMaterials) {
      material.map = defaultLidMaps.get(material) ?? null;
      material.needsUpdate = true;
    }
    if (activeDynamicTexture) {
      activeDynamicTexture.dispose();
      activeDynamicTexture = null;
    }
    draw();
  };

  const refreshArtwork = async (): Promise<void> => {
    artAbort?.abort();
    const requestId = ++artRequestId;
    if (disposed) return;

    if (!activeFaceArt) {
      restoreDefaultArt();
      return;
    }

    const controller = new AbortController();
    artAbort = controller;
    const loaded = await loadArtBitmap(activeFaceArt, controller.signal);
    if (disposed || requestId !== artRequestId) {
      loaded?.bitmap.close();
      return;
    }
    if (!loaded) {
      restoreDefaultArt();
      return;
    }

    try {
      const palette = extractArtPalette(loaded.bitmap);
      const activeColor =
        activeTrimMode === "sampled"
          ? palette.sampled
          : activeTrimMode === "complementary"
            ? palette.complementary
            : palette.gold;

      applyTrimColor(activeColor);

      const nextTexture = createShowcaseLidTexture(
        loaded.bitmap,
        loaded.width,
        loaded.height,
        activeColor,
      );
      const previousTexture = activeDynamicTexture;
      activeDynamicTexture = nextTexture;

      for (const material of lidArtMaterials) {
        material.map = nextTexture;
        material.needsUpdate = true;
      }
      previousTexture?.dispose();
      draw();
    } finally {
      loaded.bitmap.close();
    }
  };

  const visibilityChange = (): void => {
    if (document.hidden) {
      cancelAnimationFrame(animationFrame);
      animationFrame = 0;
    } else {
      scheduleTransition();
    }
  };
  document.addEventListener("visibilitychange", visibilityChange);
  reducedMotion.addEventListener("change", scheduleTransition);

  const resize = new ResizeObserver(() => {
    if (disposed) return;
    const { width, height } = host.getBoundingClientRect();
    surface.setSize(width, height);
    camera.aspect = width / Math.max(height, 1);
    // Keep horizontal clearance on narrow mobile tiles while staying generous on desktop.
    framingScale = Math.max(1, 1.18 / camera.aspect);
    camera.updateProjectionMatrix();
    draw();
  });
  resize.observe(host);

  options.signal?.addEventListener("abort", dispose, { once: true });

  try {
    const baseModel = await loadSharedCubeModel(modelUrl);
    if (disposed) {
      options.signal?.throwIfAborted();
      throw new Error("Cube box was disposed while loading.");
    }

    const model = cloneCubeInstance(baseModel);
    model.scale.setScalar(MODEL_SCALE);
    model.updateMatrixWorld(true);

    // Ground the box cleanly on y = 0 and center its camera target vertically.
    const bounds = new THREE.Box3().setFromObject(model);
    if (!bounds.isEmpty()) {
      model.position.y -= bounds.min.y;
      model.updateMatrixWorld(true);
      const groundedBounds = new THREE.Box3().setFromObject(model);
      const center = groundedBounds.getCenter(new THREE.Vector3());
      baseTargetY = center.y;
    }

    scene.add(model);

    lidNode = model.getObjectByName("Lid") ?? null;
    if (lidNode) {
      lidRestY = lidNode.position.y;
    }

    model.traverse((node) => {
      if (!(node instanceof THREE.Mesh) || !node.material) return;
      const materials = Array.isArray(node.material)
        ? node.material
        : [node.material];
      for (const material of materials) {
        if (!(material instanceof THREE.MeshStandardMaterial)) continue;
        if (material.name.includes("FP_LidShowcaseArt")) {
          lidArtMaterials.push(material);
          defaultLidMaps.set(material, material.map ?? null);
        }
        if (material.name.includes("FP_GoldTrim")) {
          trimMaterials.push(material);
        }
      }
    });

    applyTrimColor(new THREE.Color(CLASSIC_GOLD_COLOR));
    applyPose(true);
    void refreshArtwork();
  } catch (error) {
    dispose();
    throw error;
  }

  function dispose(): void {
    if (disposed) return;
    disposed = true;
    options.signal?.removeEventListener("abort", dispose);
    artAbort?.abort();
    artAbort = null;
    cancelAnimationFrame(drawFrame);
    cancelAnimationFrame(animationFrame);
    document.removeEventListener("visibilitychange", visibilityChange);
    reducedMotion.removeEventListener("change", scheduleTransition);
    resize.disconnect();

    if (activeDynamicTexture) {
      activeDynamicTexture.dispose();
      activeDynamicTexture = null;
    }
    scene.traverse((object) => {
      if (!(object instanceof THREE.Mesh)) return;
      if (!object.geometry.userData.sharedModel) object.geometry.dispose();
      const materials = Array.isArray(object.material)
        ? object.material
        : [object.material];
      for (const material of materials) material.dispose();
    });
    key.shadow.dispose();
    surface.dispose();
  }

  return {
    setFaceArt(faceArtUrl) {
      if (disposed || activeFaceArt === faceArtUrl) return;
      activeFaceArt = faceArtUrl;
      void refreshArtwork();
    },
    setTrimMode(mode) {
      if (disposed || activeTrimMode === mode) return;
      activeTrimMode = mode;
      void refreshArtwork();
    },
    setOpen(open) {
      if (disposed || wantOpen === open) return;
      wantOpen = open;
      scheduleTransition();
    },
    dispose,
  };
}
