import { applySleeveFilm, studioSleeveFilm, type SleeveFilm, type SleeveFilmKind } from "./sleeve-film";
/**
 * Interactive Three.js 3D studio preview renderer for Cosmetics:
 * - Card wear effects (real PBR wear masks, normals, and 3D crease/warp)
 * - Sleeve wear effects (canonical 3D deformed sleeve geometry, lip wave, grime, tears)
 * - Playmats & playmat effects (3D beveled neoprene tabletop slab with live canvas texture)
 */
import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  CARD_HEIGHT,
  CARD_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
} from "./card-geometry";
import { playmatEffectSpec, type PlaymatEffectId } from "./playmat-effects";
import { createPlaymatBackingMaterial, createPlaymatGeometry } from "./playmat-geometry";
import { createNeopreneRubberNormalMap } from "./surface-detail";
import {
  attachPlaymatFinish,
  bakedPlaymatMaterial,
  createPlaymatThreeTexture,
  resolvePlaymat,
  resolvePlaymatPbrProfile,
  type PlaymatSpec,
  type PlaymatTextures,
} from "./playmats";
import {
  applyWear,
  cardWearTierSpec,
  configureWearMap,
  createCardWearProfile,
  createSleeveWearProfile,
  createWearCardGeometry,
  createWornSleeveGeometries,
  filmWear,
  paperWear,
  wearMapUrl,
  sleeveWearTierSpec,
  type WearTierId,
} from "./wear-effects";

export type CosmeticEffect3DSpec =
  | {
      readonly mode: "card_wear";
      readonly tier: WearTierId;
      readonly seed: number;
      readonly cardFaceUrl: string;
      readonly magicBackUrl: string;
    }
  | {
      readonly mode: "sleeve_wear";
      readonly tier: WearTierId;
      readonly seed: number;
      readonly cardFaceUrl: string;
      readonly magicBackUrl: string;
      readonly sleeveColorHex?: number | undefined;
      readonly sleeveBackUrl?: string | undefined;
      readonly sleeveFilm?: SleeveFilmKind | null | undefined;
      readonly sleeveFinish?: "matte" | "smooth" | undefined;
    }
  | {
      readonly mode: "playmat";
      readonly playmatId: string;
      readonly effectId?: PlaymatEffectId | undefined;
      readonly effectSeed?: number | undefined;
      readonly assetBaseUrl: string;
    };

export type CosmeticEffect3DOptions = {
  readonly container: HTMLElement;
  readonly spec: CosmeticEffect3DSpec;
  readonly height?: number;
};

export type CosmeticEffect3DHandle = {
  dispose: () => void;
};

type WearSpec = Exclude<CosmeticEffect3DSpec, { mode: "playmat" }>;
// Both the picker and the rotating studio use the same WebGL renderer.
const studioMaps = new WeakMap<HTMLImageElement, THREE.Texture>();

function studioMap(image: HTMLImageElement): THREE.Texture {
  const cached = studioMaps.get(image);
  if (cached) return cached;
  const texture = configureWearMap(new THREE.Texture(image));
  studioMaps.set(image, texture);
  return texture;
}

type WearImages = {
  film: SleeveFilm | null;
  wear: THREE.Texture | null;
  face: HTMLImageElement;
  back: HTMLImageElement;
  sleeve: HTMLImageElement | null;
};

async function loadWearImages(spec: WearSpec): Promise<WearImages | null> {
  const sleeveUrl =
    spec.mode === "sleeve_wear" ? spec.sleeveBackUrl : undefined;
  const shared = spec.mode === "sleeve_wear" && spec.sleeveFilm
    ? studioSleeveFilm(spec.sleeveFilm)
    : null;
  const [face, back, sleeve, atlas] = await Promise.all([
    loadCachedImage(spec.cardFaceUrl),
    loadCachedImage(spec.magicBackUrl),
    sleeveUrl ? loadCachedImage(sleeveUrl) : null,
    spec.tier === "nm"
      ? null
      : loadCachedImage(
          wearMapUrl(spec.mode === "card_wear" ? "paper" : "film"),
        ),
    shared?.ready,
  ]);
  if (!face || !back || (sleeveUrl && !sleeve)) return null;
  if (spec.tier !== "nm" && !atlas) return null;
  return { film: shared?.film ?? null, face, back, sleeve, wear: atlas ? studioMap(atlas) : null };
}

// A torn sleeve must expose the selected card back in both the tile and the orbit view.
function buildWearMeshes(
  spec: WearSpec,
  images: WearImages,
  pivot: THREE.Group,
  maxAnisotropy: number,
  disposers: Array<() => void>,
): void {
  const printTexture = (image: HTMLImageElement) => {
    const texture = new THREE.Texture(image);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.anisotropy = maxAnisotropy;
    texture.needsUpdate = true;
    disposers.push(() => texture.dispose());
    return texture;
  };
  const face = printTexture(images.face);
  const back = printTexture(images.back);
  const sleeve = images.sleeve ? printTexture(images.sleeve) : null;
  if (spec.mode === "card_wear") {
    const tierSpec = cardWearTierSpec(spec.tier);
    const profile = createCardWearProfile(spec.seed);
    const frontMat = new THREE.MeshPhysicalMaterial({
      map: face,
      roughness: 0.34,
      metalness: 0.02,
      clearcoat: 0.28,
      clearcoatRoughness: 0.26,
    });
    const backMat = new THREE.MeshPhysicalMaterial({
      map: back,
      roughness: 0.38,
      metalness: 0.02,
      clearcoat: 0.2,
      clearcoatRoughness: 0.32,
    });
    const stockMat = new THREE.MeshStandardMaterial({
      color: tierSpec.wear > 0.35 ? 0xc8bfa8 : 0x201d19,
      roughness: 0.85,
      metalness: 0.02,
    });

    if (images.wear) {
      const surface = paperWear(images.wear, profile, tierSpec);
      applyWear(frontMat, surface, false);
      applyWear(backMat, surface, true);
    }
    const {
      front: frontGeo,
      back: backGeo,
      edge,
    } = createWearCardGeometry(profile, tierSpec.bend);
    const stockGeo = edge ?? createCardStockGeometry();

    const frontMesh = new THREE.Mesh(frontGeo, frontMat);
    const backMesh = new THREE.Mesh(backGeo, backMat);
    pivot.add(frontMesh, backMesh);
    pivot.add(new THREE.Mesh(stockGeo, stockMat));

    disposers.push(() => {
      frontGeo.dispose();
      backGeo.dispose();
      stockGeo.dispose();
      frontMat.dispose();
      backMat.dispose();
      stockMat.dispose();
    });
  } else if (spec.mode === "sleeve_wear") {
    const tierSpec = sleeveWearTierSpec(spec.tier);
    const profile = createSleeveWearProfile(spec.seed);
    const wornGeos = createWornSleeveGeometries(
      profile,
      tierSpec.cornerBend,
      tierSpec.lipWave,
      false,
      images.wear ? 56 : 36,
      images.wear ? 80 : 48,
    );
    disposers.push(wornGeos.dispose);

    // Inner Magic card visible through the clear front sleeve film.
    const cardFrontMat = new THREE.MeshPhysicalMaterial({
      map: face,
      roughness: 0.36,
      metalness: 0.02,
    });
    const cardBackMat = new THREE.MeshPhysicalMaterial({
      map: back,
      roughness: 0.4,
      metalness: 0.02,
    });
    const cardShape = createCardSilhouette();
    const cardFrontGeo = createMappedFaceGeometry(
      cardShape,
      CARD_WIDTH,
      CARD_HEIGHT,
      12,
    );
    const cardBackGeo = createMappedFaceGeometry(
      cardShape,
      CARD_WIDTH,
      CARD_HEIGHT,
      12,
    );
    cardBackGeo.rotateY(Math.PI);
    const cardFrontMesh = new THREE.Mesh(cardFrontGeo, cardFrontMat);
    cardFrontMesh.position.z = 0.003;
    const cardBackMesh = new THREE.Mesh(cardBackGeo, cardBackMat);
    cardBackMesh.position.z = -0.003;
    pivot.add(cardFrontMesh, cardBackMesh);

    const frontFilmMat = new THREE.MeshPhysicalMaterial({
      color: 0xf4f7fb,
      transparent: true,
      opacity: tierSpec.grimeHaze > 0.01 ? 0.18 : 0.09,
      roughness: 0.1,
      metalness: 0.02,
      clearcoat: 1.0,
      clearcoatRoughness: 0.08,
      depthWrite: false,
      side: THREE.DoubleSide,
    });
    const sleeveColor = spec.sleeveColorHex ?? 0x16181e;
    const isMatteSleeve = spec.sleeveFinish !== "smooth";
    const backSleeveMat = new THREE.MeshPhysicalMaterial({
      color: sleeve ? 0xffffff : sleeveColor,
      map: sleeve,
      roughness: isMatteSleeve ? 0.88 : 0.14,
      metalness: isMatteSleeve ? 0.02 : 0.04,
      clearcoat: isMatteSleeve ? 0.0 : 0.85,
      clearcoatRoughness: isMatteSleeve ? 0.8 : 0.1,
      envMapIntensity: isMatteSleeve ? 0.35 : 1.05,
      side: THREE.DoubleSide,
    });
    if (images.film) applySleeveFilm(backSleeveMat, images.film);
    const seamMat = new THREE.MeshPhysicalMaterial({
      color: new THREE.Color(sleeveColor),
      roughness: isMatteSleeve ? 0.65 : 0.24,
      metalness: 0.03,
      side: THREE.DoubleSide,
    });

    if (images.wear) {
      const surface = filmWear(images.wear, profile, tierSpec);
      applyWear(frontFilmMat, surface, false);
      applyWear(backSleeveMat, surface, true);
    }

    const frontFilmMesh = new THREE.Mesh(wornGeos.frontFilm, frontFilmMat);
    frontFilmMesh.renderOrder = 2;
    const backSleeveMesh = new THREE.Mesh(wornGeos.backFace, backSleeveMat);
    const seamMesh = new THREE.Mesh(wornGeos.seam, seamMat);
    pivot.add(backSleeveMesh, seamMesh, frontFilmMesh);

    disposers.push(() => {
      cardFrontGeo.dispose();
      cardBackGeo.dispose();
      cardFrontMat.dispose();
      cardBackMat.dispose();
      frontFilmMat.dispose();
      backSleeveMat.dispose();
      seamMat.dispose();
    });
  }
}

function previewTextures(
  spec: Extract<CosmeticEffect3DSpec, { mode: "playmat" }>,
  playmat: PlaymatSpec,
  target: "tile" | "studio",
  onReady: () => void,
  onError: (error: Error) => void,
) {
  return createPlaymatThreeTexture(playmat, {
    assetBaseUrl: spec.assetBaseUrl,
    effect: spec.effectId ? {
      id: spec.effectId,
      seed: spec.effectSeed ?? playmatEffectSpec(spec.effectId).defaultSeed,
    } : undefined,
    onReady,
    onError,
  }, target);
}

function playmatPreviewMaterial(spec: PlaymatSpec, { texture: map, maps }: PlaymatTextures) {
  const profile = resolvePlaymatPbrProfile(spec);
  if (maps) return new THREE.MeshPhysicalMaterial({ map, ...bakedPlaymatMaterial(spec, profile, maps) });
  return new THREE.MeshPhysicalMaterial({
    map,
    roughness: 0.86 - profile.clearcoat * 0.54,
    clearcoat: profile.clearcoat,
    clearcoatRoughness: profile.clearcoatRoughness,
    sheen: profile.sheen,
    sheenColor: new THREE.Color(profile.sheenColor),
    sheenRoughness: 0.45,
    envMapIntensity: 0.35,
  });
}

const PLAYMAT_WIDTH = 4.55;
const PLAYMAT_DEPTH = 2.84;

/** Center the same two-layer mat used by the table for studio rotation. */
function buildPlaymatMesh(spec: PlaymatSpec, topMat: THREE.MeshPhysicalMaterial, finish: PlaymatTextures["finish"]) {
  const height = PLAYMAT_WIDTH * 0.012;
  const { face, backing } = createPlaymatGeometry(
    PLAYMAT_WIDTH, PLAYMAT_DEPTH, height, spec.edge.kind,
  );
  const normal = createNeopreneRubberNormalMap();
  const rubber = createPlaymatBackingMaterial(normal);
  const group = new THREE.Group();
  group.rotation.x = -Math.PI / 2;
  const base = new THREE.Mesh(backing, rubber);
  const print = new THREE.Mesh(face, topMat);
  base.position.z = print.position.z = -height / 2;
  group.add(base, print);
  const releaseFinish = attachPlaymatFinish(finish, group, base, print);
  return {
    group,
    dispose: () => {
      releaseFinish?.();
      face.dispose();
      backing.dispose();
      rubber.dispose();
      normal.dispose();
    },
  };
}

export function mountCosmeticEffect3D(
  options: CosmeticEffect3DOptions,
): CosmeticEffect3DHandle {
  const { container, spec } = options;
  const height = options.height ?? 292;
  let curWidth = Math.max(container.clientWidth || 300, 120);
  let curHeight = Math.max(container.clientHeight || height, 120);

  const sharedRenderer = sharedWebGLStudio.getRenderer();
  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";
  displayCanvas.style.touchAction = "none";
  displayCanvas.style.cursor = "grab";
  container.replaceChildren(displayCanvas);

  const scene = new THREE.Scene();
  const sharedEnv = sharedWebGLStudio.getEnvironment("foil");
  if (sharedEnv) scene.environment = sharedEnv;
  scene.environmentIntensity = 0.55;

  const camera = new THREE.PerspectiveCamera(
    34,
    curWidth / curHeight,
    0.1,
    40,
  );
  const isPlaymat = spec.mode === "playmat";
  const baseCamZ = isPlaymat ? 12.0 : 8.8;
  const baseCamY = isPlaymat ? 1.55 : 0.16;
  const lookY = isPlaymat ? 0.0 : -0.18;
  // Size the resting view against the stitched corners at any yaw. The
  // chamber is portrait on desktop and very wide on compact screens.
  function framePreview(): void {
    camera.aspect = curWidth / curHeight;
    if (isPlaymat) {
      const radius = Math.hypot(PLAYMAT_WIDTH, PLAYMAT_DEPTH) / 2 + 0.03;
      const distance = Math.hypot(baseCamY, baseCamZ);
      const tangent = Math.sqrt(distance ** 2 - radius ** 2) / radius;
      const halfFov = THREE.MathUtils.degToRad(camera.fov / 2);
      const widthFit = 0.9 * tangent * Math.tan(halfFov) * camera.aspect;
      camera.zoom = Math.min(1.4, widthFit);
    }
    camera.updateProjectionMatrix();
  }
  framePreview();
  let targetCamZ = baseCamZ;
  let camZ = baseCamZ;
  camera.position.set(0, baseCamY, baseCamZ);
  camera.lookAt(0, lookY, 0);

  // Neutral gallery 3-point lighting: deep dark-ground hemisphere keeps blacks rich
  // while a crisp neutral white key light lets artwork colors pop at full saturation.
  const hemi = new THREE.HemisphereLight(0xffffff, 0x090c12, 0.36);
  scene.add(hemi);

  const keyLight = new THREE.DirectionalLight(0xffffff, 2.45);
  keyLight.position.set(2.6, 5.2, 5.4);
  scene.add(keyLight);

  const fillLight = new THREE.DirectionalLight(0xeef4ff, 0.72);
  fillLight.position.set(-4.4, 2.4, 3.8);
  scene.add(fillLight);

  const rimLight = new THREE.DirectionalLight(0xfff1d6, 1.15);
  rimLight.position.set(0.4, 3.4, -5.0);
  scene.add(rimLight);

  const pivot = new THREE.Group();
  scene.add(pivot);

  const disposers: Array<() => void> = [];
  const maxAnisotropy = Math.min(
    sharedRenderer?.capabilities.getMaxAnisotropy() ?? 4,
    8,
  );

  let needsRender = true;
  const wakeStage = (): void => {
    needsRender = true;
    sharedWebGLStudio.wake();
  };

  if (spec.mode !== "playmat") {
    void loadWearImages(spec).then((images) => {
      if (disposed) return;
      if (!images) {
        console.error("Unable to decode wear preview images", spec.mode);
        return;
      }
      buildWearMeshes(spec, images, pivot, maxAnisotropy, disposers);
      wakeStage();
    }).catch((error) => console.error("Could not load wear preview", error));
  } else {
    const playmatSpec = resolvePlaymat(spec.playmatId);
    if (!playmatSpec) {
      console.error("Unknown playmat", spec.playmatId);
      return { dispose: () => displayCanvas.remove() };
    }
    pivot.visible = false;
    const pack = previewTextures(spec, playmatSpec, "studio", () => {
      pivot.visible = true;
      wakeStage();
    }, (error) => console.error(error));
    pack.texture.anisotropy = maxAnisotropy;
    const topMat = playmatPreviewMaterial(playmatSpec, pack);
    const playmat = buildPlaymatMesh(playmatSpec, topMat, pack.finish);
    pivot.add(playmat.group);

    disposers.push(() => {
      pack.cancel();
      playmat.dispose();
      pack.texture.dispose();
      topMat.dispose();
    });
  }

  // Interactive pointer orbit + gentle showcase motion.
  const reducedMotion =
    typeof window !== "undefined" &&
    window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

  const baseRotX = isPlaymat ? 0.62 : 0.06;
  const baseRotY =
    spec.mode === "sleeve_wear"
      ? Math.PI - 0.28
      : isPlaymat
        ? -0.18
        : -0.28;
  let rotX = baseRotX;
  let rotY = baseRotY;
  let targetRotX = baseRotX;
  let targetRotY = baseRotY;
  let dragging = false;
  let lastX = 0;
  let lastY = 0;
  let userDragged = false;

  const liveId = `effect-stage:${spec.mode}:${Math.random().toString(36).slice(2)}`;
  const onPointerDown = (event: PointerEvent): void => {
    if (!event.isPrimary || event.button !== 0) return;
    dragging = true;
    userDragged = true;
    sharedWebGLStudio.setInteracting(liveId, true);
    lastX = event.clientX;
    lastY = event.clientY;
    displayCanvas.setPointerCapture(event.pointerId);
    displayCanvas.style.cursor = "grabbing";
    wakeStage();
  };
  const onPointerMove = (event: PointerEvent): void => {
    if (!dragging) return;
    const dx = event.clientX - lastX;
    const dy = event.clientY - lastY;
    lastX = event.clientX;
    lastY = event.clientY;
    targetRotY += dx * 0.011;
    if (isPlaymat) {
      // The print is one-sided. Keep the printed face in view during a drag.
      targetRotY = THREE.MathUtils.clamp(targetRotY, -0.46, 0.46);
    }
    targetRotX = THREE.MathUtils.clamp(
      targetRotX + dy * 0.009,
      isPlaymat ? 0.31 : -1.15,
      isPlaymat ? 1.12 : 1.25,
    );
    wakeStage();
  };
  const endDrag = (): void => {
    dragging = false;
    sharedWebGLStudio.setInteracting(liveId, false);
    displayCanvas.style.cursor = "grab";
    wakeStage();
  };
  const onWheel = (event: WheelEvent): void => {
    event.preventDefault();
    const minZ = isPlaymat ? 4.2 : 3.6;
    const maxZ = isPlaymat ? 18.0 : 16.0;
    targetCamZ = Math.max(
      minZ,
      Math.min(maxZ, targetCamZ + event.deltaY * 0.008),
    );
    wakeStage();
  };
  const onVisibilityChange = (): void => {
    if (typeof document !== "undefined" && !document.hidden) {
      wakeStage();
    }
  };
  displayCanvas.addEventListener("pointerdown", onPointerDown);
  displayCanvas.addEventListener("pointermove", onPointerMove);
  displayCanvas.addEventListener("pointerup", endDrag);
  displayCanvas.addEventListener("pointercancel", endDrag);
  displayCanvas.addEventListener("wheel", onWheel, { passive: false });
  if (typeof document !== "undefined") {
    document.addEventListener("visibilitychange", onVisibilityChange);
  }

  const resizeObserver = new ResizeObserver((entries) => {
    const entry = entries[0];
    if (!entry) return;
    curWidth = Math.max(Math.round(entry.contentRect.width), 120);
    curHeight = Math.max(Math.round(entry.contentRect.height) || height, 100);
    framePreview();
    wakeStage();
  });
  resizeObserver.observe(container);

  let disposed = false;
  const startTime = performance.now();

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: liveId,
    isActive: () => {
      if (disposed) return false;
      if (typeof document !== "undefined" && document.hidden) return false;
      if (needsRender || dragging) return true;
      const continuous = !reducedMotion && (!isPlaymat || !userDragged);
      if (continuous) return true;
      return (
        Math.abs(targetRotX - rotX) > 0.0005 ||
        Math.abs(targetRotY - rotY) > 0.0005 ||
        Math.abs(targetCamZ - camZ) > 0.002
      );
    },
    render: (_renderer, now, dtSec) => {
      if (disposed) return;
      needsRender = false;
      const dt = Math.min(dtSec, 0.05);
      const elapsed = (now - startTime) * 0.001;
      if (!dragging && !reducedMotion) {
        if (isPlaymat) {
          if (!userDragged) {
            targetRotY = baseRotY + Math.sin(elapsed * 0.55) * 0.22;
            targetRotX = baseRotX + Math.sin(elapsed * 0.4) * 0.05;
          }
        } else {
          targetRotY += dt * 0.27;
          if (!userDragged) {
            targetRotX = baseRotX + Math.sin(elapsed * 0.65) * 0.045;
          }
        }
      }
      const rotLerp = 1 - Math.exp(-9 * dt);
      const zoomLerp = 1 - Math.exp(-10 * dt);
      rotX += (targetRotX - rotX) * rotLerp;
      rotY += (targetRotY - rotY) * rotLerp;
      camZ += (targetCamZ - camZ) * zoomLerp;
      const zoomRatio = camZ / baseCamZ;
      camera.position.set(0, lookY + (baseCamY - lookY) * zoomRatio, camZ);
      camera.lookAt(0, lookY, 0);
      pivot.rotation.set(rotX, rotY, 0);
      const dpr = sharedWebGLStudio.previewDpr(true);
      sharedWebGLStudio.renderAndBlit(
        scene,
        camera,
        displayCanvas,
        curWidth,
        curHeight,
        dpr,
        1.08,
      );
    },
  });

  return {
    dispose: () => {
      disposed = true;
      sharedWebGLStudio.setInteracting(liveId, false);
      unregisterLive();
      resizeObserver.disconnect();
      if (typeof document !== "undefined") {
        document.removeEventListener("visibilitychange", onVisibilityChange);
      }
      displayCanvas.removeEventListener("pointerdown", onPointerDown);
      displayCanvas.removeEventListener("pointermove", onPointerMove);
      displayCanvas.removeEventListener("pointerup", endDrag);
      displayCanvas.removeEventListener("pointercancel", endDrag);
      displayCanvas.removeEventListener("wheel", onWheel);
      for (const fn of disposers) fn();
      displayCanvas.remove();
    },
  };
}

const cachedCardImages = new Map<string, Promise<HTMLImageElement | null>>();

function loadCachedImage(url: string): Promise<HTMLImageElement | null> {
  const isDataUrl = url.startsWith("data:");
  if (!isDataUrl) {
    const existing = cachedCardImages.get(url);
    if (existing) return existing;
  }
  const promise = new Promise<HTMLImageElement | null>((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => {
      if (!isDataUrl) cachedCardImages.delete(url);
      resolve(null);
    };
    img.src = url;
  });
  if (!isDataUrl) cachedCardImages.set(url, promise);
  return promise;
}

/**
 * Render an actual 3D studio snapshot of a card_wear or sleeve_wear effect
 * using the single shared WebGL studio so grid tiles match the left 3D
 * showcase exactly without allocating per-tile WebGL contexts.
 */
export async function renderCosmeticEffectTile3D(
  spec: Extract<CosmeticEffect3DSpec, { mode: "card_wear" | "sleeve_wear" }>,
  width = 200,
  height = 280,
  signal?: AbortSignal,
): Promise<string | null> {
  if (signal?.aborted) return null;
  try {
    if (!sharedWebGLStudio.getRenderer()) return null;

    const images = await loadWearImages(spec);
    if (!images || signal?.aborted) return null;

    return await new Promise<string | null>((resolve) => {
      let settled = false;
      let cancelQueued: (() => void) | null = null;
      const finish = (value: string | null): void => {
        if (settled) return;
        settled = true;
        if (signal) signal.removeEventListener("abort", onAbort);
        resolve(value);
      };
      const onAbort = (): void => {
        cancelQueued?.();
        finish(null);
      };
      if (signal) {
        if (signal.aborted) {
          finish(null);
          return;
        }
        signal.addEventListener("abort", onAbort, { once: true });
      }

      cancelQueued = sharedWebGLStudio.enqueueStill(() => {
        if (settled || signal?.aborted) {
          finish(null);
          return;
        }
        const disposers: Array<() => void> = [];
        try {
          const vp = sharedWebGLStudio.prepareViewport(width, height);
          if (!vp) {
            finish(null);
            return;
          }
          const { renderer, pixelW, pixelH, srcY } = vp;
          renderer.toneMappingExposure = 1.16;

          const scene = new THREE.Scene();
          const sharedEnv = sharedWebGLStudio.getEnvironment("foil");
          if (sharedEnv) scene.environment = sharedEnv;
          scene.environmentIntensity = 0.55;

          const camera = new THREE.PerspectiveCamera(32, pixelW / pixelH, 0.1, 40);
          camera.position.set(0, 0.04, 7.6);
          camera.lookAt(0, 0, 0);

          // Match mountCosmeticEffect3D's exact neutral gallery 3-point lighting + PMREM so grid
          // tiles look identical to the left 3D showcase with generous breathing room.
          scene.add(new THREE.HemisphereLight(0xffffff, 0x090c12, 0.36));
          const keyLight = new THREE.DirectionalLight(0xffffff, 2.45);
          keyLight.position.set(2.6, 5.2, 5.4);
          scene.add(keyLight);
          const fillLight = new THREE.DirectionalLight(0xeef4ff, 0.72);
          fillLight.position.set(-4.4, 2.4, 3.8);
          scene.add(fillLight);
          const rimLight = new THREE.DirectionalLight(0xfff1d6, 1.15);
          rimLight.position.set(0.4, 3.4, -5.0);
          scene.add(rimLight);

          const pivot = new THREE.Group();
          pivot.rotation.set(0.06, -0.24, 0);
          scene.add(pivot);

          if (spec.mode === "sleeve_wear") pivot.rotation.y += Math.PI;
          buildWearMeshes(spec, images, pivot, Math.min(8, renderer.capabilities.getMaxAnisotropy()), disposers);

          renderer.render(scene, camera);
          const dataUrl = sharedWebGLStudio.captureRegionDataUrl(
            pixelW,
            pixelH,
            srcY,
            "image/png",
          );
          finish(dataUrl);
        } catch {
          finish(null);
        } finally {
          for (const fn of disposers) fn();
        }
      });
    });
  } catch {
    return null;
  }
}

/**
 * Render an exact 3D beveled neoprene playmat studio still (with optional
 * playmat effect) using `sharedWebGLStudio` so grid tiles match the left 3D
 * showcase 1:1.
 *
 * Image/SVG painting runs concurrently, then the WebGL snapshot is serialized
 * through `sharedWebGLStudio.enqueueStill` using the monotonic shared viewport
 * so simultaneous tiles never thrash or clobber the renderer.
 */
export async function renderCosmeticPlaymatTile3D(
  spec: Extract<CosmeticEffect3DSpec, { mode: "playmat" }>,
  width = 260,
  height = 164,
  signal?: AbortSignal,
): Promise<string | null> {
  if (signal?.aborted) return null;
  let pack: PlaymatTextures | undefined;
  try {
    if (!sharedWebGLStudio.getRenderer()) return null;
    const playmatSpec = resolvePlaymat(spec.playmatId);
    if (!playmatSpec) return null;

    const loadedOk = await new Promise<boolean>((resolve) => {
      let settled = false;
      const finish = (ok: boolean): void => {
        if (settled) return;
        settled = true;
        window.clearTimeout(timer);
        if (signal) signal.removeEventListener("abort", onAbort);
        resolve(ok);
      };
      const onAbort = (): void => {
        finish(false);
      };
      if (signal) {
        if (signal.aborted) {
          resolve(false);
          return;
        }
        signal.addEventListener("abort", onAbort, { once: true });
      }
      const timer = window.setTimeout(() => {
        finish(false);
      }, 10000);
      pack = previewTextures(
        spec,
        playmatSpec,
        width > 512 ? "studio" : "tile",
        () => finish(true),
        () => finish(false),
      );
    });

    if (!loadedOk || !pack || signal?.aborted) return null;
    const loaded = pack;

    return await new Promise<string | null>((resolve) => {
      let settled = false;
      let cancelQueued: (() => void) | null = null;
      const finish = (value: string | null): void => {
        if (settled) return;
        settled = true;
        if (signal) signal.removeEventListener("abort", onAbort);
        resolve(value);
      };
      const onAbort = (): void => {
        cancelQueued?.();
        finish(null);
      };
      if (signal) {
        if (signal.aborted) {
          finish(null);
          return;
        }
        signal.addEventListener("abort", onAbort, { once: true });
      }

      cancelQueued = sharedWebGLStudio.enqueueStill(() => {
        if (settled || signal?.aborted) {
          finish(null);
          return;
        }
        let playmat: ReturnType<typeof buildPlaymatMesh> | null = null;
        let topMat: THREE.MeshPhysicalMaterial | null = null;
        try {
          const vp = sharedWebGLStudio.prepareViewport(width, height);
          if (!vp) {
            finish(null);
            return;
          }
          const { renderer, pixelW, pixelH, srcY } = vp;
          loaded.texture.anisotropy = Math.min(renderer.capabilities.getMaxAnisotropy(), 8);

          renderer.toneMappingExposure = 1.16;

          const scene = new THREE.Scene();
          const sharedEnv = sharedWebGLStudio.getEnvironment("foil");
          if (sharedEnv) scene.environment = sharedEnv;
          scene.environmentIntensity = 0.55;

          const camera = new THREE.PerspectiveCamera(32, pixelW / pixelH, 0.1, 40);
          camera.position.set(0, 0.82, 6.2);
          camera.lookAt(0, 0, 0);

          scene.add(new THREE.HemisphereLight(0xffffff, 0x090c12, 0.36));
          const keyLight = new THREE.DirectionalLight(0xffffff, 2.45);
          keyLight.position.set(2.6, 5.2, 5.4);
          scene.add(keyLight);
          const fillLight = new THREE.DirectionalLight(0xeef4ff, 0.72);
          fillLight.position.set(-4.4, 2.4, 3.8);
          scene.add(fillLight);
          const rimLight = new THREE.DirectionalLight(0xfff1d6, 1.15);
          rimLight.position.set(0.4, 3.4, -5.0);
          scene.add(rimLight);

          topMat = playmatPreviewMaterial(playmatSpec, loaded);
          playmat = buildPlaymatMesh(playmatSpec, topMat, loaded.finish);
          const pivot = new THREE.Group();
          pivot.rotation.set(0.62, -0.18, 0);
          pivot.add(playmat.group);
          scene.add(pivot);

          renderer.render(scene, camera);
          const dataUrl = sharedWebGLStudio.captureRegionDataUrl(
            pixelW,
            pixelH,
            srcY,
            "image/png",
          );
          finish(dataUrl);
        } catch {
          finish(null);
        } finally {
          playmat?.dispose();
          topMat?.dispose();
        }
      });
    });
  } catch {
    return null;
  } finally {
    pack?.cancel();
    pack?.texture.dispose();
  }
}
