import * as THREE from "three";
import { createBoxSurface } from "./box-renderer";
import { DEFAULT_BOX_VIEW } from "./box-view";
import {
  CLASSIC_GOLD_COLOR,
  computeCoverCropRect,
  extractArtPalette,
  type CubeTrimMode,
} from "./cube-art-palette";
import { buildLuxuryCubeBoxRig } from "./cube-box-geometry";

/** Gentle hinged lid tilt + slight lift on hover revealing the velvet interior & cube cards. */
const LID_OPEN_PITCH_RAD = -0.32;
const LID_OPEN_LIFT = 0.14;
/**
 * Heroic shelf distance matched to `DeckBox` (`FOV = 30°`, `DEFAULT_BOX_VIEW`
 * azimuth `+21.63°`, elevation `11.07°`), keeping full clearance on hover open.
 */
const BASE_CAMERA_DISTANCE = 4.75;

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

type SharedCubeMaterials = {
  leatherColorImage: HTMLImageElement | null;
  leatherColor: THREE.Texture | null;
  leatherNormal: THREE.Texture | null;
  leatherRoughness: THREE.Texture | null;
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

function loadTextureSafe(
  url: string,
  colorSpace: THREE.ColorSpace,
): Promise<THREE.Texture | null> {
  return new Promise((resolve) => {
    const loader = new THREE.TextureLoader();
    loader.setCrossOrigin("anonymous");
    loader.load(
      url,
      (texture) => {
        texture.colorSpace = colorSpace;
        texture.wrapS = THREE.RepeatWrapping;
        texture.wrapT = THREE.RepeatWrapping;
        texture.anisotropy = 8;
        texture.needsUpdate = true;
        resolve(texture);
      },
      undefined,
      () => resolve(null),
    );
  });
}

function loadImageSafe(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function loadSharedCubeMaterials(
  assetRoot: string,
): Promise<SharedCubeMaterials> {
  let pending = sharedAssetsCache.get(assetRoot);
  if (!pending) {
    const leatherColorUrl = new URL("materials/leather-color.jpg", assetRoot)
      .href;
    pending = Promise.all([
      loadImageSafe(leatherColorUrl),
      loadTextureSafe(leatherColorUrl, THREE.SRGBColorSpace),
      loadTextureSafe(
        new URL("materials/leather-normal.jpg", assetRoot).href,
        THREE.NoColorSpace,
      ),
      loadTextureSafe(
        new URL("materials/leather-roughness.jpg", assetRoot).href,
        THREE.NoColorSpace,
      ),
      loadImageSafe(new URL("logo.svg", assetRoot).href),
    ]).then(
      ([
        leatherColorImage,
        leatherColor,
        leatherNormal,
        leatherRoughness,
        logoImage,
      ]) => ({
        leatherColorImage,
        leatherColor,
        leatherNormal,
        leatherRoughness,
        logoImage,
      }),
    );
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
 * Generates the default pebbled obsidian leather front flap texture with the
 * centered 24k gold Spellwake mark—no loud borders or chrome, matching `DeckBox`.
 */
function createDefaultLeatherFlapTexture(
  leatherImage: HTMLImageElement | null,
  logoImage: HTMLImageElement | null,
): THREE.CanvasTexture {
  const width = 1024;
  const height = 356;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.fillStyle = "#1b1d23";
    ctx.fillRect(0, 0, width, height);

    if (leatherImage && leatherImage.naturalWidth > 0) {
      ctx.globalCompositeOperation = "multiply";
      ctx.globalAlpha = 0.85;
      ctx.drawImage(leatherImage, 0, 0, width, height);
      ctx.globalCompositeOperation = "source-over";
      ctx.globalAlpha = 1;
    }

    // Subtle soft leather edge darkening so the flap blends seamlessly.
    const vignette = ctx.createRadialGradient(
      width * 0.5,
      height * 0.45,
      height * 0.25,
      width * 0.5,
      height * 0.5,
      width * 0.62,
    );
    vignette.addColorStop(0, "rgba(255,255,255,0.03)");
    vignette.addColorStop(1, "rgba(0,0,0,0.34)");
    ctx.fillStyle = vignette;
    ctx.fillRect(0, 0, width, height);

    if (logoImage && logoImage.naturalWidth > 0 && logoImage.naturalHeight > 0) {
      const targetH = 186;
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

  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}

/**
 * Composites showcase card artwork into the pebbled obsidian leather front flap
 * using the same physical leather-ink blend pipeline as `DeckBox`:
 * obsidian leather base, leather grain multiplied into the ink, soft 4-sided
 * `destination-in` alpha feathering so art melts organically into the leather,
 * and a dual-pass multiply + source-over print.
 */
function createFlushCardArtTexture(
  image: CanvasImageSource,
  sourceWidth: number,
  sourceHeight: number,
  leatherImage: HTMLImageElement | null,
): THREE.CanvasTexture {
  const width = 1024;
  const height = 356;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    // 1. Base pebbled obsidian leather surface matching the rest of the box.
    ctx.fillStyle = "#1b1d23";
    ctx.fillRect(0, 0, width, height);
    if (leatherImage && leatherImage.naturalWidth > 0) {
      ctx.save();
      ctx.globalCompositeOperation = "multiply";
      ctx.globalAlpha = 0.85;
      ctx.drawImage(leatherImage, 0, 0, width, height);
      ctx.restore();
    }
    const baseVignette = ctx.createRadialGradient(
      width * 0.5,
      height * 0.45,
      height * 0.25,
      width * 0.5,
      height * 0.5,
      width * 0.62,
    );
    baseVignette.addColorStop(0, "rgba(255,255,255,0.03)");
    baseVignette.addColorStop(1, "rgba(0,0,0,0.34)");
    ctx.fillStyle = baseVignette;
    ctx.fillRect(0, 0, width, height);

    // 2. Offscreen artwork print pass with leather grain + 4-sided feathering.
    const printCanvas = document.createElement("canvas");
    printCanvas.width = width;
    printCanvas.height = height;
    const print = printCanvas.getContext("2d");
    if (print) {
      const crop = computeCoverCropRect(
        sourceWidth,
        sourceHeight,
        width,
        height,
      );
      print.save();
      print.filter = "saturate(1.06) contrast(1.05) brightness(1.04)";
      print.drawImage(
        image,
        crop.sx,
        crop.sy,
        crop.sw,
        crop.sh,
        0,
        0,
        width,
        height,
      );
      print.filter = "none";

      // Multiply leather grain into the ink so texture pores read through
      // without dulling the artwork.
      if (leatherImage && leatherImage.naturalWidth > 0) {
        print.globalCompositeOperation = "multiply";
        print.globalAlpha = 0.18;
        print.drawImage(leatherImage, 0, 0, width, height);
        print.globalAlpha = 1;
      }

      // Tight, crisp edge feathering right at the outer stitched perimeter so
      // the artwork fills the whole front flap and melts cleanly into the bevel
      // (matching DeckBox's full-flap presentation).
      print.globalCompositeOperation = "destination-in";
      const vFade = print.createLinearGradient(0, 0, 0, height);
      vFade.addColorStop(0, "rgba(0,0,0,0)");
      vFade.addColorStop(0.03, "rgba(0,0,0,0.55)");
      vFade.addColorStop(0.075, "rgba(0,0,0,0.98)");
      vFade.addColorStop(0.925, "rgba(0,0,0,0.98)");
      vFade.addColorStop(0.97, "rgba(0,0,0,0.55)");
      vFade.addColorStop(1, "rgba(0,0,0,0)");
      print.fillStyle = vFade;
      print.fillRect(0, 0, width, height);

      const hFade = print.createLinearGradient(0, 0, width, 0);
      hFade.addColorStop(0, "rgba(0,0,0,0)");
      hFade.addColorStop(0.025, "rgba(0,0,0,0.55)");
      hFade.addColorStop(0.06, "rgba(0,0,0,1)");
      hFade.addColorStop(0.94, "rgba(0,0,0,1)");
      hFade.addColorStop(0.975, "rgba(0,0,0,0.55)");
      hFade.addColorStop(1, "rgba(0,0,0,0)");
      print.fillStyle = hFade;
      print.fillRect(0, 0, width, height);
      print.restore();

      // 3. Dual-pass composite onto the leather base (identical to DeckBox).
      ctx.save();
      ctx.globalCompositeOperation = "multiply";
      ctx.globalAlpha = 0.14;
      ctx.drawImage(printCanvas, 0, 0);
      ctx.restore();
      ctx.drawImage(printCanvas, 0, 0);
    }
  }

  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}

/**
 * Mounts the luxury beveled leather 3D Cube Vault on the shared WebGL renderer,
 * facing the exact same heroic shelf direction (`DEFAULT_BOX_VIEW`: +21.63°
 * azimuth, 11.07° elevation, 30° FOV) and warm atelier lighting rig as `DeckBox`.
 */
export async function mountCubeBoxMotion(
  host: HTMLElement,
  modelUrl: string,
  options: {
    faceArt?: string | null;
    trimMode?: CubeTrimMode;
    signal?: AbortSignal;
    /** Called after the 2D canvas receives a freshly rendered 3D frame. */
    onDraw?: () => void;
  } = {},
): Promise<CubeBoxMotion> {
  options.signal?.throwIfAborted();

  const surface = createBoxSurface(
    Math.min(window.devicePixelRatio, 1.5),
    () => draw(),
  );
  const canvas = surface.canvas;
  canvas.setAttribute("aria-label", "Animated 3D leather cube vault");
  canvas.setAttribute("role", "img");
  canvas.style.touchAction = "pan-y";
  host.append(canvas);

  const scene = new THREE.Scene();
  scene.environmentIntensity = 0.55;

  // Match DeckBox's 30° FOV and exact 3-point warm atelier lighting rig.
  const camera = new THREE.PerspectiveCamera(30, 1, 0.02, 40);
  scene.add(new THREE.HemisphereLight(0xd5e4ff, 0x3d3028, 0.72));

  const key = new THREE.DirectionalLight(0xffe1b5, 2.55);
  key.position.set(-3, 5, 4);
  key.castShadow = true;
  key.shadow.mapSize.set(512, 512);
  key.shadow.camera.left = -2.4;
  key.shadow.camera.right = 2.4;
  key.shadow.camera.top = 2.4;
  key.shadow.camera.bottom = -2.4;
  key.shadow.normalBias = 0.015;
  scene.add(key);

  const rim = new THREE.DirectionalLight(0xa4bfff, 1.45);
  rim.position.set(3, 3, -3);
  scene.add(rim);

  const ground = new THREE.Mesh(
    new THREE.PlaneGeometry(32, 32),
    new THREE.ShadowMaterial({ opacity: 0.28 }),
  );
  ground.rotation.x = -Math.PI / 2;
  ground.position.y = -0.002;
  ground.receiveShadow = true;
  scene.add(ground);

  const goldDefault = new THREE.Color(CLASSIC_GOLD_COLOR);
  const rig = buildLuxuryCubeBoxRig(goldDefault);
  scene.add(rig.root);

  let disposed = false;
  let sharedAssets: SharedCubeMaterials | null = null;
  let activeDynamicTexture: THREE.CanvasTexture | null = null;
  let defaultFlapTexture: THREE.CanvasTexture | null = null;

  let activeFaceArt: string | null = options.faceArt ?? null;
  let activeTrimMode: CubeTrimMode = options.trimMode ?? "gold";
  let artAbort: AbortController | null = null;
  let artRequestId = 0;

  let wantOpen = false;
  let liftProgress = 0;
  let velocity = 0;
  let animationFrame = 0;
  let drawFrame = 0;
  let previousTime = 0;
  let framingScale = 1;
  const baseTargetY = 0.7;
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  const updateCamera = (): void => {
    const dist = BASE_CAMERA_DISTANCE * framingScale;
    // Keep camera target fixed so the cube box base stays planted on the shelf
    // while only the lid lifts and tilts open on hover.
    camera.position.setFromSphericalCoords(
      dist,
      THREE.MathUtils.degToRad(90 - DEFAULT_BOX_VIEW.elevation),
      THREE.MathUtils.degToRad(DEFAULT_BOX_VIEW.azimuth),
    );
    camera.position.y += baseTargetY;
    camera.lookAt(0, baseTargetY, 0);
  };

  const draw = (): void => {
    if (disposed || drawFrame) return;
    drawFrame = requestAnimationFrame(() => {
      drawFrame = 0;
      if (!disposed) {
        updateCamera();
        surface.render(scene, camera);
        if (canvas.width > 0 && canvas.height > 0) {
          options.onDraw?.();
        }
      }
    });
  };

  const applyPose = (scheduleDraw = true): void => {
    if (disposed) return;
    rig.lidPivot.position.y = rig.lidRestY + LID_OPEN_LIFT * liftProgress;
    rig.lidPivot.rotation.x = LID_OPEN_PITCH_RAD * liftProgress;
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
    if (Math.abs(liftProgress - target) < 0.0005 && Math.abs(velocity) < 0.005) {
      liftProgress = target;
      velocity = 0;
    }
    applyPose(false);
    updateCamera();
    surface.render(scene, camera);
    if (liftProgress !== target || velocity !== 0) {
      animationFrame = requestAnimationFrame(animate);
    }
  };

  const scheduleTransition = (): void => {
    if (disposed || document.hidden) return;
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

  const applyTrimColor = (color: THREE.Color): void => {
    for (const material of rig.trimMaterials) {
      material.color.copy(color);
      material.metalness = 0.86;
      material.roughness = 0.28;
      material.needsUpdate = true;
    }
  };

  const restoreDefaultArt = (): void => {
    const gold = new THREE.Color(CLASSIC_GOLD_COLOR);
    applyTrimColor(gold);
    if (!defaultFlapTexture) {
      defaultFlapTexture = createDefaultLeatherFlapTexture(
        sharedAssets?.leatherColorImage ?? null,
        sharedAssets?.logoImage ?? null,
      );
    }
    rig.frontArtMaterial.map = defaultFlapTexture;
    rig.frontArtMaterial.normalMap = sharedAssets?.leatherNormal ?? null;
    rig.frontArtMaterial.normalScale.set(0.65, 0.65);
    rig.frontArtMaterial.roughness = 0.76;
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

      // Keep clasp hardware warm satin-brass or subtly art-tinted.
      applyTrimColor(activeColor);

      const nextTexture = createFlushCardArtTexture(
        loaded.bitmap,
        loaded.width,
        loaded.height,
        sharedAssets?.leatherColorImage ?? null,
      );
      const previousTexture = activeDynamicTexture;
      activeDynamicTexture = nextTexture;

      rig.frontArtMaterial.map = nextTexture;
      rig.frontArtMaterial.normalMap = sharedAssets?.leatherNormal ?? null;
      rig.frontArtMaterial.normalScale.set(0.38, 0.38);
      rig.frontArtMaterial.roughnessMap =
        sharedAssets?.leatherRoughness ?? null;
      rig.frontArtMaterial.roughness = 0.62;
      rig.frontArtMaterial.needsUpdate = true;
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
      velocity = 0;
    } else {
      scheduleTransition();
    }
  };
  document.addEventListener("visibilitychange", visibilityChange);
  reducedMotion.addEventListener("change", scheduleTransition);

  const applyHostSize = (): void => {
    const { width, height } = host.getBoundingClientRect();
    if (width <= 0 || height <= 0) return;
    surface.setSize(width, height);
    camera.aspect = width / Math.max(height, 1);
    framingScale = Math.max(1, 1.32 / camera.aspect);
    camera.updateProjectionMatrix();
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

    // Bind real pebbled leather PBR maps shared with our Deck Boxes.
    for (const material of rig.leatherMaterials) {
      if (sharedAssets.leatherColor) {
        material.map = sharedAssets.leatherColor;
      }
      if (sharedAssets.leatherNormal) {
        material.normalMap = sharedAssets.leatherNormal;
        material.normalScale.set(0.85, 0.85);
      }
      if (sharedAssets.leatherRoughness) {
        material.roughnessMap = sharedAssets.leatherRoughness;
      }
      material.needsUpdate = true;
    }

    await refreshArtwork();
    if (disposed) {
      options.signal?.throwIfAborted();
      throw new Error("Cube box was disposed while loading.");
    }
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
    scene.traverse((object) => {
      if (!(object instanceof THREE.Mesh)) return;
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
