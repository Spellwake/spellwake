/**
 * Interactive Three.js 3D studio preview renderer for Cosmetics:
 * - Card wear effects (real PBR wear masks, normals, and 3D crease/warp)
 * - Sleeve wear effects (canonical 3D deformed sleeve geometry, lip wave, grime, tears)
 * - Playmats & playmat effects (3D beveled neoprene tabletop slab with live canvas texture)
 */
import * as THREE from "three";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  CARD_CORNER_RADIUS,
  CARD_HEIGHT,
  CARD_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
} from "./card-geometry";
import type { PlaymatEffectId } from "./playmat-effects";
import { paintPlaymatCanvas, resolvePlaymat } from "./playmats";
import {
  cardWearTierSpec,
  createCardWearProfile,
  createCardWearTextures,
  createSleeveWearProfile,
  createSleeveWearTextures,
  createWornSleeveGeometries,
  patchCardFaceMaterial,
  patchSleeveBackMaterial,
  patchSleeveFrontMaterial,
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

function makeFallbackCardTexture(label: "face" | "back"): THREE.CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 256;
  canvas.height = 358;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const grad = ctx.createLinearGradient(0, 0, 256, 358);
    if (label === "face") {
      grad.addColorStop(0, "#232a36");
      grad.addColorStop(0.5, "#151a24");
      grad.addColorStop(1, "#0d1118");
    } else {
      grad.addColorStop(0, "#3b2819");
      grad.addColorStop(0.5, "#23170e");
      grad.addColorStop(1, "#160e09");
    }
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 256, 358);
    ctx.strokeStyle = label === "face" ? "#c9a86b" : "#9c7b49";
    ctx.lineWidth = 6;
    ctx.strokeRect(10, 10, 236, 338);
  }
  const tex = new THREE.CanvasTexture(canvas);
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

function loadImageTexture(
  url: string,
  fallback: THREE.CanvasTexture,
  onSwap: (tex: THREE.Texture) => void,
  maxAnisotropy: number,
): () => void {
  let cancelled = false;
  let loaded: THREE.Texture | null = null;
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.onload = () => {
    if (cancelled) return;
    const tex = new THREE.Texture(img);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = maxAnisotropy;
    tex.needsUpdate = true;
    loaded = tex;
    onSwap(tex);
  };
  img.src = url;
  return () => {
    cancelled = true;
    loaded?.dispose();
    fallback.dispose();
  };
}

/** Subdivided rounded card face with subtle physical 3D bend/warp for higher wear tiers. */
function buildSubdividedCardFace(
  width: number,
  height: number,
  radius: number,
  bend: number,
  seed: number,
  zOffset: number,
  flipBack: boolean,
): THREE.BufferGeometry {
  const segX = 28;
  const segY = 38;
  const cols = segX + 1;
  const rows = segY + 1;
  const pos = new Float32Array(cols * rows * 3);
  const uv = new Float32Array(cols * rows * 2);
  const halfW = width * 0.5;
  const halfH = height * 0.5;
  const cornerSignX = seed % 2 === 0 ? 1 : -1;
  const cornerSignY = Math.floor(seed / 3) % 2 === 0 ? 1 : -1;

  for (let iy = 0; iy < rows; iy++) {
    const v = iy / segY;
    for (let ix = 0; ix < cols; ix++) {
      const u = ix / segX;
      const idx = iy * cols + ix;
      let px = (u - 0.5) * width;
      let py = (v - 0.5) * height;
      const dx = Math.max(0, Math.abs(px) - (halfW - radius));
      const dy = Math.max(0, Math.abs(py) - (halfH - radius));
      const dist = Math.hypot(dx, dy);
      if (dist > radius && dist > 1e-6) {
        const pull = (dist - radius) / dist;
        px -= Math.sign(px) * dx * pull;
        py -= Math.sign(py) * dy * pull;
      }

      let warpZ = 0;
      if (bend > 0.001) {
        // Gentle center arch + folded corner lift so the wear reads clearly in 3D.
        const nx = px / halfW;
        const ny = py / halfH;
        const arch = (1 - nx * nx * 0.65) * Math.cos(ny * 1.45) * 0.045 * bend;
        const cx = nx * cornerSignX;
        const cy = ny * cornerSignY;
        const corner = Math.max(0, cx + cy - 1.12);
        const cornerLift = corner * corner * 0.36 * bend;
        const crease =
          Math.max(0, 1 - Math.abs(nx * 0.72 + ny * 0.69 - 0.15) * 7.5) *
          0.018 *
          bend;
        warpZ = arch + cornerLift - crease;
      }

      pos[idx * 3] = px;
      pos[idx * 3 + 1] = py;
      pos[idx * 3 + 2] = zOffset + warpZ;
      uv[idx * 2] = flipBack ? 1 - (px / width + 0.5) : px / width + 0.5;
      uv[idx * 2 + 1] = py / height + 0.5;
    }
  }

  const indices: number[] = [];
  for (let iy = 0; iy < segY; iy++) {
    for (let ix = 0; ix < segX; ix++) {
      const a = iy * cols + ix;
      if (flipBack) {
        indices.push(a, a + cols + 1, a + 1, a, a + cols, a + cols + 1);
      } else {
        indices.push(a, a + 1, a + cols + 1, a, a + cols + 1, a + cols);
      }
    }
  }

  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.BufferAttribute(pos, 3));
  geometry.setAttribute("uv", new THREE.BufferAttribute(uv, 2));
  geometry.setIndex(indices);
  geometry.computeVertexNormals();
  return geometry;
}

/** Build a 3D beveled rectangular neoprene playmat with UV-mapped top face. */
function buildPlaymatMesh(
  width: number,
  depth: number,
  thickness: number,
  radius: number,
  topMat: THREE.Material,
  edgeMat: THREE.Material,
): { group: THREE.Group; dispose: () => void } {
  const group = new THREE.Group();
  const shape = createCardSilhouette(width, depth, radius);

  const slabGeo = new THREE.ExtrudeGeometry(shape, {
    depth: thickness,
    bevelEnabled: true,
    bevelSize: 0.018,
    bevelThickness: 0.016,
    bevelSegments: 3,
    curveSegments: 16,
    steps: 1,
  });
  slabGeo.translate(0, 0, -thickness * 0.5);
  slabGeo.rotateX(-Math.PI / 2);

  const slabMesh = new THREE.Mesh(slabGeo, edgeMat);
  group.add(slabMesh);

  const topGeo = createMappedFaceGeometry(shape, width, depth, 16);
  topGeo.rotateX(-Math.PI / 2);
  topGeo.translate(0, thickness * 0.5 + 0.0175, 0);
  const topMesh = new THREE.Mesh(topGeo, topMat);
  group.add(topMesh);

  return {
    group,
    dispose: () => {
      slabGeo.dispose();
      topGeo.dispose();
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

  if (spec.mode === "card_wear") {
    const tierSpec = cardWearTierSpec(spec.tier);
    const profile = createCardWearProfile(spec.seed);
    const frontWear = createCardWearTextures(profile, false, 256, 360);
    const backWear = createCardWearTextures(profile, true, 256, 360);
    disposers.push(frontWear.dispose, backWear.dispose);

    const faceFallback = makeFallbackCardTexture("face");
    const backFallback = makeFallbackCardTexture("back");

    const frontMat = new THREE.MeshPhysicalMaterial({
      map: faceFallback,
      roughness: 0.34,
      metalness: 0.02,
      clearcoat: 0.28,
      clearcoatRoughness: 0.26,
    });
    const backMat = new THREE.MeshPhysicalMaterial({
      map: backFallback,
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

    if (tierSpec.wear > 0.001 || tierSpec.bend > 0.001) {
      patchCardFaceMaterial(
        frontMat,
        {
          wearAmount: { value: tierSpec.wear },
          bendAmount: { value: tierSpec.bend },
          wearMask: { value: frontWear.maskTex },
        },
        frontWear.normalTex,
        tierSpec.wear,
        tierSpec.bend,
      );
      patchCardFaceMaterial(
        backMat,
        {
          wearAmount: { value: tierSpec.wear },
          bendAmount: { value: tierSpec.bend },
          wearMask: { value: backWear.maskTex },
        },
        backWear.normalTex,
        tierSpec.wear,
        tierSpec.bend,
      );
    }

    disposers.push(
      loadImageTexture(
        spec.cardFaceUrl,
        faceFallback,
        (tex) => {
          frontMat.map = tex;
          frontMat.needsUpdate = true;
          wakeStage();
        },
        maxAnisotropy,
      ),
      loadImageTexture(
        spec.magicBackUrl,
        backFallback,
        (tex) => {
          backMat.map = tex;
          backMat.needsUpdate = true;
          wakeStage();
        },
        maxAnisotropy,
      ),
    );

    const frontGeo = buildSubdividedCardFace(
      CARD_WIDTH,
      CARD_HEIGHT,
      CARD_CORNER_RADIUS,
      tierSpec.bend,
      spec.seed,
      0.0085,
      false,
    );
    const backGeo = buildSubdividedCardFace(
      CARD_WIDTH,
      CARD_HEIGHT,
      CARD_CORNER_RADIUS,
      tierSpec.bend,
      spec.seed,
      -0.0085,
      true,
    );
    const stockGeo = createCardStockGeometry();

    const frontMesh = new THREE.Mesh(frontGeo, frontMat);
    const backMesh = new THREE.Mesh(backGeo, backMat);
    pivot.add(frontMesh, backMesh);
    if (tierSpec.bend <= 0.001) {
      pivot.add(new THREE.Mesh(stockGeo, stockMat));
    }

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
    const frontWear = createSleeveWearTextures(profile, false, 256, 360);
    const backWear = createSleeveWearTextures(profile, true, 256, 360);
    const wornGeos = createWornSleeveGeometries(
      profile,
      tierSpec.cornerBend,
      tierSpec.lipWave,
      false,
      40,
      54,
    );
    disposers.push(frontWear.dispose, backWear.dispose, wornGeos.dispose);

    // Inner Magic card visible through the clear front sleeve film.
    const faceFallback = makeFallbackCardTexture("face");
    const backFallback = makeFallbackCardTexture("back");
    const cardFrontMat = new THREE.MeshPhysicalMaterial({
      map: faceFallback,
      roughness: 0.36,
      metalness: 0.02,
    });
    const cardBackMat = new THREE.MeshPhysicalMaterial({
      map: backFallback,
      roughness: 0.4,
      metalness: 0.02,
    });
    disposers.push(
      loadImageTexture(
        spec.cardFaceUrl,
        faceFallback,
        (tex) => {
          cardFrontMat.map = tex;
          cardFrontMat.needsUpdate = true;
          wakeStage();
        },
        maxAnisotropy,
      ),
      loadImageTexture(
        spec.magicBackUrl,
        backFallback,
        (tex) => {
          cardBackMat.map = tex;
          cardBackMat.needsUpdate = true;
          wakeStage();
        },
        maxAnisotropy,
      ),
    );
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

    const uniforms = {
      bend: { value: tierSpec.cornerBend },
      grime: { value: tierSpec.grimeHaze },
      maskFront: { value: frontWear.maskTex },
      maskBack: { value: backWear.maskTex },
    };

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
      color: sleeveColor,
      roughness: isMatteSleeve ? 0.88 : 0.14,
      metalness: isMatteSleeve ? 0.02 : 0.04,
      clearcoat: isMatteSleeve ? 0.0 : 0.85,
      clearcoatRoughness: isMatteSleeve ? 0.8 : 0.1,
      envMapIntensity: isMatteSleeve ? 0.35 : 1.05,
      side: THREE.DoubleSide,
    });
    if (spec.sleeveBackUrl) {
      const sleeveFallback = makeFallbackCardTexture("back");
      disposers.push(
        loadImageTexture(
          spec.sleeveBackUrl,
          sleeveFallback,
          (tex) => {
            backSleeveMat.map = tex;
            backSleeveMat.color.setHex(0xffffff);
            backSleeveMat.needsUpdate = true;
            wakeStage();
          },
          maxAnisotropy,
        ),
      );
    }
    const seamMat = new THREE.MeshPhysicalMaterial({
      color: new THREE.Color(sleeveColor),
      roughness: isMatteSleeve ? 0.65 : 0.24,
      metalness: 0.03,
      side: THREE.DoubleSide,
    });

    if (tierSpec.cornerBend > 0.001 || tierSpec.grimeHaze > 0.001) {
      patchSleeveFrontMaterial(
        frontFilmMat,
        uniforms,
        frontWear.normalTex,
        tierSpec.cornerBend,
        tierSpec.grimeHaze,
      );
      patchSleeveBackMaterial(
        backSleeveMat,
        uniforms,
        backWear.normalTex,
        tierSpec.cornerBend,
        tierSpec.grimeHaze,
      );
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
  } else {
    const playmatSpec =
      resolvePlaymat(spec.playmatId) ?? resolvePlaymat("woven-natural-linen");
    const canvas = document.createElement("canvas");
    canvas.width = 1024;
    canvas.height = 640;
    const ctx = canvas.getContext("2d");
    const texture = new THREE.CanvasTexture(canvas);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.anisotropy = maxAnisotropy;

    if (ctx && playmatSpec) {
      const cancelPaint = paintPlaymatCanvas(ctx, 1024, 640, playmatSpec, {
        assetBaseUrl: spec.assetBaseUrl,
        ...(spec.effectId
          ? {
              effect: {
                id: spec.effectId,
                seed: spec.effectSeed ?? 1,
              },
            }
          : {}),
        onReady: () => {
          texture.needsUpdate = true;
          wakeStage();
        },
      });
      texture.needsUpdate = true;
      if (cancelPaint) disposers.push(cancelPaint);
    }

    const topMat = new THREE.MeshPhysicalMaterial({
      map: texture,
      roughness: 0.74,
      metalness: 0.0,
      sheen: 0.0,
      envMapIntensity: 0.35,
    });
    const edgeMat = new THREE.MeshStandardMaterial({
      color: 0x161920,
      roughness: 0.92,
      metalness: 0.04,
    });

    const playmat = buildPlaymatMesh(4.55, 2.84, 0.075, 0.14, topMat, edgeMat);
    pivot.add(playmat.group);

    disposers.push(() => {
      playmat.dispose();
      texture.dispose();
      topMat.dispose();
      edgeMat.dispose();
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

  const onPointerDown = (event: PointerEvent): void => {
    if (!event.isPrimary || event.button !== 0) return;
    dragging = true;
    userDragged = true;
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
    targetRotX = Math.max(
      -1.15,
      Math.min(1.25, targetRotX + dy * 0.009),
    );
    wakeStage();
  };
  const endDrag = (): void => {
    dragging = false;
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
    camera.aspect = curWidth / curHeight;
    camera.updateProjectionMatrix();
    wakeStage();
  });
  resizeObserver.observe(container);

  let disposed = false;
  const startTime = performance.now();

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: `effect-stage:${spec.mode}:${Math.random().toString(36).slice(2)}`,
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
    render: (_renderer, now) => {
      if (disposed) return;
      needsRender = false;
      const elapsed = (now - startTime) * 0.001;
      if (!dragging && !reducedMotion) {
        if (isPlaymat) {
          if (!userDragged) {
            targetRotY = baseRotY + Math.sin(elapsed * 0.55) * 0.22;
            targetRotX = baseRotX + Math.sin(elapsed * 0.4) * 0.05;
          }
        } else {
          targetRotY += 0.0045;
          if (!userDragged) {
            targetRotX = baseRotX + Math.sin(elapsed * 0.65) * 0.045;
          }
        }
      }
      rotX += (targetRotX - rotX) * 0.12;
      rotY += (targetRotY - rotY) * 0.12;
      camZ += (targetCamZ - camZ) * 0.14;
      const zoomRatio = camZ / baseCamZ;
      camera.position.set(0, lookY + (baseCamY - lookY) * zoomRatio, camZ);
      camera.lookAt(0, lookY, 0);
      pivot.rotation.set(rotX, rotY, 0);
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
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

    const [faceImg, sleeveBackImg] = await Promise.all([
      loadCachedImage(spec.cardFaceUrl),
      spec.mode === "sleeve_wear" && spec.sleeveBackUrl
        ? loadCachedImage(spec.sleeveBackUrl)
        : Promise.resolve(null),
    ]);
    if (signal?.aborted) return null;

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

          const faceTex = faceImg
            ? (() => {
                const t = new THREE.Texture(faceImg);
                t.colorSpace = THREE.SRGBColorSpace;
                t.needsUpdate = true;
                return t;
              })()
            : makeFallbackCardTexture("face");
          disposers.push(() => faceTex.dispose());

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

          if (spec.mode === "card_wear") {
            const tierSpec = cardWearTierSpec(spec.tier);
            const profile = createCardWearProfile(spec.seed);
            const frontWear = createCardWearTextures(profile, false, 256, 360);
            disposers.push(frontWear.dispose);

            const frontMat = new THREE.MeshPhysicalMaterial({
              map: faceTex,
              roughness: 0.34,
              metalness: 0.02,
              clearcoat: 0.28,
              clearcoatRoughness: 0.26,
            });
            const stockMat = new THREE.MeshStandardMaterial({
              color: tierSpec.wear > 0.35 ? 0xc8bfa8 : 0x201d19,
              roughness: 0.85,
              metalness: 0.02,
            });
            if (tierSpec.wear > 0.001 || tierSpec.bend > 0.001) {
              patchCardFaceMaterial(
                frontMat,
                {
                  wearAmount: { value: tierSpec.wear },
                  bendAmount: { value: tierSpec.bend },
                  wearMask: { value: frontWear.maskTex },
                },
                frontWear.normalTex,
                tierSpec.wear,
                tierSpec.bend,
              );
            }
            const stockGeo = createCardStockGeometry();
            const frontGeo = buildSubdividedCardFace(
              CARD_WIDTH,
              CARD_HEIGHT,
              CARD_CORNER_RADIUS,
              tierSpec.bend,
              spec.seed,
              0.0085,
              false,
            );
            pivot.add(
              new THREE.Mesh(stockGeo, stockMat),
              new THREE.Mesh(frontGeo, frontMat),
            );
            disposers.push(() => {
              stockGeo.dispose();
              frontGeo.dispose();
              frontMat.dispose();
              stockMat.dispose();
            });
          } else {
            const tierSpec = sleeveWearTierSpec(spec.tier);
            const profile = createSleeveWearProfile(spec.seed);
            const frontWear = createSleeveWearTextures(profile, false, 256, 360);
            const backWear = createSleeveWearTextures(profile, true, 256, 360);
            const wornGeos = createWornSleeveGeometries(
              profile,
              tierSpec.cornerBend,
              tierSpec.lipWave,
              false,
              40,
              54,
            );
            disposers.push(frontWear.dispose, backWear.dispose, wornGeos.dispose);

            const cardShape = createCardSilhouette();
            const cardFrontGeo = createMappedFaceGeometry(
              cardShape,
              CARD_WIDTH,
              CARD_HEIGHT,
              12,
            );
            cardFrontGeo.translate(0, 0, 0.002);
            const cardFrontMat = new THREE.MeshStandardMaterial({
              map: faceTex,
              roughness: 0.45,
              metalness: 0.02,
            });
            pivot.add(new THREE.Mesh(cardFrontGeo, cardFrontMat));
            // Show the sleeve back first, matching the Sleeves tab and the left preview.
            pivot.rotation.y = Math.PI - 0.24;
            pivot.rotation.x = 0.06;

            const uniforms = {
              bend: { value: tierSpec.cornerBend },
              grime: { value: tierSpec.grimeHaze },
              maskFront: { value: frontWear.maskTex },
              maskBack: { value: backWear.maskTex },
            };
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
            const sleeveBackTex = sleeveBackImg
              ? (() => {
                  const t = new THREE.Texture(sleeveBackImg);
                  t.colorSpace = THREE.SRGBColorSpace;
                  t.needsUpdate = true;
                  return t;
                })()
              : null;
            if (sleeveBackTex) disposers.push(() => sleeveBackTex.dispose());
            const isMatteSleeve = spec.sleeveFinish !== "smooth";
            const backSleeveMat = new THREE.MeshPhysicalMaterial({
              color: sleeveBackTex ? 0xffffff : sleeveColor,
              ...(sleeveBackTex ? { map: sleeveBackTex } : {}),
              roughness: isMatteSleeve ? 0.88 : 0.14,
              metalness: isMatteSleeve ? 0.02 : 0.04,
              clearcoat: isMatteSleeve ? 0.0 : 0.85,
              clearcoatRoughness: isMatteSleeve ? 0.8 : 0.1,
              envMapIntensity: isMatteSleeve ? 0.35 : 1.05,
              side: THREE.DoubleSide,
            });
            const seamMat = new THREE.MeshPhysicalMaterial({
              color: new THREE.Color(sleeveColor),
              roughness: isMatteSleeve ? 0.65 : 0.24,
              metalness: 0.03,
              side: THREE.DoubleSide,
            });
            if (tierSpec.cornerBend > 0.001 || tierSpec.grimeHaze > 0.001) {
              patchSleeveFrontMaterial(
                frontFilmMat,
                uniforms,
                frontWear.normalTex,
                tierSpec.cornerBend,
                tierSpec.grimeHaze,
              );
              patchSleeveBackMaterial(
                backSleeveMat,
                uniforms,
                backWear.normalTex,
                tierSpec.cornerBend,
                tierSpec.grimeHaze,
              );
            }
            const frontFilmMesh = new THREE.Mesh(wornGeos.frontFilm, frontFilmMat);
            frontFilmMesh.renderOrder = 2;
            pivot.add(
              new THREE.Mesh(wornGeos.backFace, backSleeveMat),
              new THREE.Mesh(wornGeos.seam, seamMat),
              frontFilmMesh,
            );
            disposers.push(() => {
              cardFrontGeo.dispose();
              cardFrontMat.dispose();
              frontFilmMat.dispose();
              backSleeveMat.dispose();
              seamMat.dispose();
            });
          }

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
  try {
    if (!sharedWebGLStudio.getRenderer()) return null;
    const playmatSpec =
      resolvePlaymat(spec.playmatId) ?? resolvePlaymat("woven-natural-linen");
    if (!playmatSpec) return null;

    const canvas = document.createElement("canvas");
    canvas.width = 512;
    canvas.height = 320;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    const loadedOk = await new Promise<boolean>((resolve) => {
      let settled = false;
      let cancelPaint: (() => void) | undefined;
      const finish = (ok: boolean): void => {
        if (settled) return;
        settled = true;
        window.clearTimeout(timer);
        if (signal) signal.removeEventListener("abort", onAbort);
        resolve(ok);
      };
      const onAbort = (): void => {
        cancelPaint?.();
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
        cancelPaint?.();
        finish(false);
      }, 10000);
      cancelPaint = paintPlaymatCanvas(ctx, 512, 320, playmatSpec, {
        assetBaseUrl: spec.assetBaseUrl,
        ...(spec.effectId
          ? {
              effect: {
                id: spec.effectId,
                seed: spec.effectSeed ?? 1,
              },
            }
          : {}),
        onReady: () => finish(true),
      });
    });

    if (!loadedOk || signal?.aborted) return null;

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
        let texture: THREE.CanvasTexture | null = null;
        let topMat: THREE.MeshPhysicalMaterial | null = null;
        let edgeMat: THREE.MeshStandardMaterial | null = null;
        try {
          const vp = sharedWebGLStudio.prepareViewport(width, height);
          if (!vp) {
            finish(null);
            return;
          }
          const { renderer, pixelW, pixelH, srcY } = vp;
          texture = new THREE.CanvasTexture(canvas);
          texture.colorSpace = THREE.SRGBColorSpace;
          texture.anisotropy = Math.min(renderer.capabilities.getMaxAnisotropy(), 8);
          texture.needsUpdate = true;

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

          topMat = new THREE.MeshPhysicalMaterial({
            map: texture,
            roughness: 0.74,
            metalness: 0.0,
            sheen: 0.0,
            envMapIntensity: 0.35,
          });
          edgeMat = new THREE.MeshStandardMaterial({
            color: 0x161920,
            roughness: 0.92,
            metalness: 0.04,
          });

          playmat = buildPlaymatMesh(4.55, 2.84, 0.075, 0.14, topMat, edgeMat);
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
          texture?.dispose();
          topMat?.dispose();
          edgeMat?.dispose();
        }
      });
    });
  } catch {
    return null;
  }
}
