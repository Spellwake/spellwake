import * as THREE from "three";
import { DEFAULT_CUBE_TRIM } from "./box-appearance";
import { createBoxSurface } from "./box-renderer";
import {
  CLASSIC_GOLD_COLOR,
  computeCoverCropRect,
  sampleCubeArtwork,
  type CubeTrimMode,
} from "./cube-art-palette";
import {
  burnishLeatherSides,
  contactShadow,
  paintLeatherGrain,
  printOnLeather,
  surface,
} from "./leather-finish";
import {
  loadLeatherMaps,
  boxImage,
  type LeatherMaps,
} from "./leather-material";
import {
  buildLuxuryCubeBoxRig,
  CUBE_FLAP_WIDTH,
  CUBE_PRINT_ASPECT,
} from "./cube-box-geometry";

export type CubeBoxMotion = {
  setFaceArt: (faceArtUrl: string | null) => void;
  setTrimMode: (mode: CubeTrimMode) => void;
  setOpen: (open: boolean) => void;
  dispose: () => void;
};

type SharedCubeMaterials = {
  leather: LeatherMaps | null;
  logoImage: HTMLImageElement | null;
};

const sharedAssetsCache = new Map<string, Promise<SharedCubeMaterials>>();

/** Resolves the public asset root (e.g. `/`) from `modelUrl` (`.../models/cube_fatpack_box.glb`). */
function resolveAssetRoot(modelUrl: string): string {
  try {
    const resolved = new URL(modelUrl, document.baseURI);
    const idx = resolved.pathname.lastIndexOf("/models/");
    if (idx >= 0) {
      resolved.pathname = `${resolved.pathname.slice(0, idx + 1)}`;
      resolved.search = "";
      resolved.hash = "";
      return resolved.href;
    }
    return new URL("./", resolved).href;
  } catch {
    return document.baseURI;
  }
}

function loadSharedCubeMaterials(
  assetRoot: string,
): Promise<SharedCubeMaterials> {
  let pending = sharedAssetsCache.get(assetRoot);
  if (!pending) {
    pending = Promise.all([
      loadLeatherMaps(assetRoot).catch((error: unknown) => {
        console.warn("Showing the Cube without leather maps.", error);
        return null;
      }),
      boxImage(new URL("logo.svg", assetRoot).href).catch((error: unknown) => {
        console.warn("Unable to load the Cube crest.", error);
        return null;
      }),
    ]).then(([leather, logoImage]) => {
      if (!leather || !logoImage) sharedAssetsCache.delete(assetRoot);
      return { leather, logoImage };
    });
    sharedAssetsCache.set(assetRoot, pending);
  }
  return pending;
}

/** Eagerly downloads and caches the shared leather PBR maps and Spellwake crest. */
export async function preloadCubeBoxModel(modelUrl: string): Promise<void> {
  await loadSharedCubeMaterials(resolveAssetRoot(modelUrl));
}

/** Fetches external card artwork via CORS into an ImageBitmap so WebGL textures never taint. */
async function loadArtBitmap(
  url: string,
  signal?: AbortSignal,
): Promise<ImageBitmap | null> {
  try {
    const response = await fetch(url, {
      mode: "cors",
      credentials: "omit",
      signal: signal ?? null,
    });
    if (!response.ok) return null;
    const blob = await response.blob();
    signal?.throwIfAborted();
    return await createImageBitmap(blob);
  } catch (error) {
    if (signal?.aborted) return null;
    console.warn("Unable to load cube showcase artwork:", url, error);
    return null;
  }
}

/** The artwork and the crest sit on the same dyed, burnished leather. */
function createFlapTexture(
  grain: HTMLCanvasElement | null,
  dye: THREE.Color,
  print:
    | { image: ImageBitmap; alignment: number }
    | { logo: HTMLImageElement | null },
): THREE.CanvasTexture {
  const width = 1024;
  const height = Math.round(width / CUBE_PRINT_ASPECT);
  const ctx = surface(height, width);
  const canvas = ctx.canvas;
  ctx.fillStyle = dye.getStyle();
  ctx.fillRect(0, 0, width, height);
  if (grain) paintLeatherGrain(ctx, grain, CUBE_FLAP_WIDTH);
  if ("image" in print) {
    const { image, alignment } = print;
    const crop = computeCoverCropRect(
      image.width,
      image.height,
      width,
      height,
      alignment,
    );
    printOnLeather(ctx, image, crop, grain, CUBE_FLAP_WIDTH);
  } else {
    const logoImage = print.logo;
    if (
      logoImage &&
      logoImage.naturalWidth > 0 &&
      logoImage.naturalHeight > 0
    ) {
      const targetH = 208;
      const targetW =
        (logoImage.naturalWidth / logoImage.naturalHeight) * targetH;
      // Subtle recessed deboss shadow behind the gold foil mark.
      ctx.save();
      ctx.shadowColor = "rgba(0, 0, 0, 0.55)";
      ctx.shadowBlur = 8;
      ctx.shadowOffsetY = 3;
      ctx.drawImage(
        logoImage,
        (width - targetW) / 2,
        (height - targetH) / 2,
        targetW,
        targetH,
      );
      ctx.restore();
    }
  }

  burnishLeatherSides(ctx, CUBE_FLAP_WIDTH);
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}

/** Frame the full travel of the lid once. The camera stays put as the flap opens. */
function frameCase(
  rig: ReturnType<typeof buildLuxuryCubeBoxRig>,
  camera: THREE.OrthographicCamera,
) {
  camera.position.setFromSphericalCoords(
    6,
    THREE.MathUtils.degToRad(85),
    THREE.MathUtils.degToRad(9),
  );
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld();
  const bounds = new THREE.Box3();
  const projected = new THREE.Box3();
  const view = new THREE.Matrix4();
  for (const progress of [0, 0.5, 1]) {
    rig.setPose(progress);
    rig.root.updateMatrixWorld(true);
    rig.root.traverse((mesh) => {
      if (!(mesh instanceof THREE.Mesh)) return;
      const source = mesh instanceof THREE.InstancedMesh ? mesh : mesh.geometry;
      if (!source.boundingBox) source.computeBoundingBox();
      if (!source.boundingBox) return;
      view.multiplyMatrices(camera.matrixWorldInverse, mesh.matrixWorld);
      bounds.union(projected.copy(source.boundingBox).applyMatrix4(view));
    });
  }
  rig.setPose(0);
  const center = bounds.getCenter(new THREE.Vector3());
  const size = bounds.getSize(new THREE.Vector3());
  return (aspect: number) => {
    const halfWidth = Math.max(size.x * 0.556, size.y * aspect * 0.53);
    const halfHeight = halfWidth / aspect;
    camera.left = center.x - halfWidth;
    camera.right = center.x + halfWidth;
    camera.top = center.y + halfHeight;
    camera.bottom = center.y - halfHeight;
    camera.updateProjectionMatrix();
  };
}

/** Mount the hinged case using the shared box renderer. */
export async function mountCubeBoxMotion(
  host: HTMLElement,
  modelUrl: string,
  options: {
    faceArt?: string | null;
    trimMode?: CubeTrimMode;
    signal?: AbortSignal;
    /** A temporary crest during a failed or pending art request must not be cached. */
    onDraw?: (cacheable: boolean) => void;
  } = {},
): Promise<CubeBoxMotion> {
  options.signal?.throwIfAborted();

  const surface = createBoxSurface(Math.min(window.devicePixelRatio, 1.5), () =>
    draw(),
  );
  const canvas = surface.canvas;
  canvas.setAttribute("aria-label", "Animated 3D leather cube vault");
  canvas.setAttribute("role", "img");
  canvas.style.touchAction = "pan-y";
  // A square selector, the shelf and the Draft dialog share one snapshot.
  // Letterbox the actual canvas in the host so their cached pixels all align.
  canvas.style.position = "absolute";
  canvas.style.inset = "0";
  canvas.style.margin = "auto";
  host.append(canvas);

  const scene = new THREE.Scene();
  // The wide orthographic front reflects the same part of the studio across
  // its full width. Keep the softbox off the flat panel and on the rolled rim.
  scene.environmentIntensity = 0.395;
  scene.environmentRotation.y = 0.18;
  const camera = new THREE.OrthographicCamera(-1, 1, 1, -1, 0.1, 20);
  scene.add(new THREE.HemisphereLight(0xd5e4ff, 0x3d3028, 0.7));
  const key = new THREE.DirectionalLight(0xffe1b5, 2.5);
  key.position.set(-3, 5, 4);
  key.castShadow = true;
  key.shadow.mapSize.set(512, 512);
  Object.assign(key.shadow.camera, {
    left: -1.9,
    right: 1.9,
    top: 2.35,
    bottom: -1.45,
  });
  key.shadow.normalBias = 0.008;
  scene.add(key);
  const rim = new THREE.DirectionalLight(0xa4bfff, 1.4);
  rim.position.set(3, 3, -3);
  scene.add(rim);
  const ground = contactShadow(3.15, 1.84);
  scene.add(ground);
  const goldDefault = new THREE.Color(CLASSIC_GOLD_COLOR);
  const rig = buildLuxuryCubeBoxRig(goldDefault);
  scene.add(rig.root);
  const frame = frameCase(rig, camera);

  let disposed = false;
  let sharedAssets: SharedCubeMaterials | null = null;
  let activeDynamicTexture: THREE.CanvasTexture | null = null;
  let defaultFlapTexture: THREE.CanvasTexture | null = null;

  let activeFaceArt: string | null = options.faceArt ?? null;
  let activeTrimMode: CubeTrimMode = options.trimMode ?? DEFAULT_CUBE_TRIM;
  let artAbort: AbortController | null = null;
  let artRequestId = 0;
  let cacheable = false;

  let wantOpen = false;
  let liftProgress = 0;
  let velocity = 0;
  let animationFrame = 0;
  let drawFrame = 0;
  let previousTime = 0;
  let ready = false;
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  const draw = (): void => {
    if (disposed || !ready || drawFrame) return;
    drawFrame = requestAnimationFrame(() => {
      drawFrame = 0;
      if (!disposed) {
        surface.render(scene, camera);
        if (canvas.width > 0 && canvas.height > 0) {
          options.onDraw?.(cacheable);
        }
      }
    });
  };

  const applyPose = (scheduleDraw = true): void => {
    if (disposed) return;
    rig.setPose(liftProgress);
    host.dataset.openProgress = liftProgress.toFixed(4);
    if (scheduleDraw) draw();
  };

  const animate = (now: number): void => {
    animationFrame = 0;
    if (disposed) return;
    const target = wantOpen ? 1 : 0;
    const elapsed = Math.min((now - previousTime) / 1000, 0.05);
    previousTime = now;
    // Critically damped spring matched to DeckBox hover physics.
    const frequency = target ? 18 : 23;
    const offset = liftProgress - target;
    const coefficient = velocity + frequency * offset;
    const decay = Math.exp(-frequency * elapsed);
    liftProgress = target + (offset + coefficient * elapsed) * decay;
    velocity = (velocity - frequency * coefficient * elapsed) * decay;
    if (liftProgress < 0 || liftProgress > 1) {
      liftProgress = Math.max(0, Math.min(1, liftProgress));
      velocity = 0;
    }
    if (
      Math.abs(liftProgress - target) < 0.0005 &&
      Math.abs(velocity) < 0.005
    ) {
      liftProgress = target;
      velocity = 0;
    }
    applyPose(false);
    surface.render(scene, camera);
    if (liftProgress === 0) options.onDraw?.(cacheable);
    if (liftProgress !== target || velocity !== 0) {
      animationFrame = requestAnimationFrame(animate);
    }
  };

  const scheduleTransition = (): void => {
    if (disposed || document.hidden || !ready) return;
    if (reducedMotion.matches) {
      cancelAnimationFrame(animationFrame);
      animationFrame = 0;
      liftProgress = wantOpen ? 1 : 0;
      velocity = 0;
      applyPose(true);
    } else if (!animationFrame) {
      previousTime = performance.now();
      animationFrame = requestAnimationFrame(animate);
    }
  };

  const restoreDefaultArt = (): void => {
    const dye = new THREE.Color(0x54565f);
    rig.setFinish(dye, goldDefault);
    if (!defaultFlapTexture) {
      defaultFlapTexture = createFlapTexture(
        sharedAssets?.leather?.grain.canvas ?? null,
        dye,
        {
          logo: sharedAssets?.logoImage ?? null,
        },
      );
    }
    rig.frontArtMaterial.map = defaultFlapTexture;
    rig.frontArtMaterial.needsUpdate = true;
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

    // Retry missing materials on the next mount. A flat fallback should not
    // become the saved shelf thumbnail for a fully textured case.
    cacheable =
      !activeFaceArt && !!sharedAssets?.leather && !!sharedAssets.logoImage;
    if (!activeFaceArt) {
      restoreDefaultArt();
      return;
    }

    const controller = new AbortController();
    artAbort = controller;
    const loaded = await loadArtBitmap(activeFaceArt, controller.signal);
    if (disposed || requestId !== artRequestId) {
      loaded?.close();
      return;
    }
    if (!loaded) {
      restoreDefaultArt();
      return;
    }

    try {
      const { palette, dye, alignment } = sampleCubeArtwork(
        loaded,
        CUBE_PRINT_ASPECT,
      );
      rig.setFinish(dye, palette[activeTrimMode]);
      const nextTexture = createFlapTexture(
        sharedAssets?.leather?.grain.canvas ?? null,
        dye,
        {
          image: loaded,
          alignment,
        },
      );
      const previousTexture = activeDynamicTexture;
      activeDynamicTexture = nextTexture;

      rig.frontArtMaterial.map = nextTexture;
      rig.frontArtMaterial.needsUpdate = true;
      previousTexture?.dispose();
      cacheable = !!sharedAssets?.leather;
      draw();
    } catch (error) {
      console.warn("Unable to print cube artwork.", error);
      restoreDefaultArt();
    } finally {
      loaded.close();
    }
  };

  const visibilityChange = (): void => {
    if (document.hidden) {
      cancelAnimationFrame(animationFrame);
      animationFrame = 0;
      velocity = 0;
    } else {
      scheduleTransition();
    }
  };
  document.addEventListener("visibilitychange", visibilityChange);
  reducedMotion.addEventListener("change", scheduleTransition);

  let previousWidth = 0;
  const applyHostSize = (): void => {
    const { clientWidth: width, clientHeight: height } = host;
    if (width <= 0 || height <= 0) return;
    const aspect = 1.4;
    const caseWidth = Math.min(width, height * aspect);
    if (caseWidth === previousWidth) return;
    previousWidth = caseWidth;
    surface.setSize(caseWidth, caseWidth / aspect);
    frame(aspect);
  };
  const resize = new ResizeObserver(() => {
    if (disposed) return;
    applyHostSize();
    draw();
  });
  resize.observe(host);
  applyHostSize();

  options.signal?.addEventListener("abort", dispose, { once: true });

  try {
    sharedAssets = await loadSharedCubeMaterials(resolveAssetRoot(modelUrl));
    if (disposed) {
      options.signal?.throwIfAborted();
      throw new Error("Cube box was disposed while loading.");
    }

    if (sharedAssets.leather) rig.setLeather(sharedAssets.leather);
    await refreshArtwork();
    if (disposed) {
      options.signal?.throwIfAborted();
      throw new Error("Cube box was disposed while loading.");
    }
    ready = true;
    applyPose(true);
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
    if (defaultFlapTexture) {
      defaultFlapTexture.dispose();
      defaultFlapTexture = null;
    }
    ground.material.map?.dispose();
    scene.traverse((object) => {
      if (!(object instanceof THREE.Mesh)) return;
      if (object instanceof THREE.InstancedMesh) object.dispose();
      object.geometry.dispose();
      const materials = Array.isArray(object.material)
        ? object.material
        : [object.material];
      for (const material of materials) {
        if (material instanceof THREE.MeshStandardMaterial) {
          // Do not dispose shared cached leather PBR textures.
          material.map = null;
          material.normalMap = null;
          material.roughnessMap = null;
        }
        material.dispose();
      }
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
