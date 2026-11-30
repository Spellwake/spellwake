/**
 * Interactive Three.js 3D studio preview renderer for Cosmetics:
 * - Card wear effects (real PBR wear masks, normals, and 3D crease/warp)
 * - Sleeve wear effects (canonical 3D deformed sleeve geometry, lip wave, grime, tears)
 * - Playmats & playmat effects (3D beveled neoprene tabletop slab with live canvas texture)
 */
import * as THREE from "three";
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
  const initialWidth = Math.max(container.clientWidth || 300, 120);

  const renderer = new THREE.WebGLRenderer({
    antialias: true,
    alpha: true,
    powerPreference: "high-performance",
  });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.setSize(initialWidth, height);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.08;
  renderer.domElement.style.display = "block";
  renderer.domElement.style.width = "100%";
  renderer.domElement.style.height = "100%";
  renderer.domElement.style.touchAction = "none";
  container.replaceChildren(renderer.domElement);

  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(34, initialWidth / height, 0.1, 40);
  const isPlaymat = spec.mode === "playmat";
  camera.position.set(0, isPlaymat ? 1.1 : 0.18, isPlaymat ? 7.3 : 6.75);
  camera.lookAt(0, 0, 0);

  // Studio 3-point lighting matching CosmeticSleeve3D's warm-gold key + cool fill.
  const hemi = new THREE.HemisphereLight(0xf6efe0, 0x1a2232, 0.92);
  scene.add(hemi);

  const keyLight = new THREE.DirectionalLight(0xfff4df, 1.55);
  keyLight.position.set(3.2, 4.8, 5.2);
  scene.add(keyLight);

  const fillLight = new THREE.DirectionalLight(0x88b4e8, 0.65);
  fillLight.position.set(-4.2, 1.6, 3.4);
  scene.add(fillLight);

  const rimLight = new THREE.DirectionalLight(0xf0c97e, 0.72);
  rimLight.position.set(0.4, 2.8, -5.0);
  scene.add(rimLight);

  const pivot = new THREE.Group();
  scene.add(pivot);

  const disposers: Array<() => void> = [];
  const maxAnisotropy = Math.min(renderer.capabilities.getMaxAnisotropy(), 8);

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
        },
        maxAnisotropy,
      ),
      loadImageTexture(
        spec.magicBackUrl,
        backFallback,
        (tex) => {
          backMat.map = tex;
          backMat.needsUpdate = true;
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
        },
        maxAnisotropy,
      ),
      loadImageTexture(
        spec.magicBackUrl,
        backFallback,
        (tex) => {
          cardBackMat.map = tex;
          cardBackMat.needsUpdate = true;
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
    const backSleeveMat = new THREE.MeshPhysicalMaterial({
      color: 0x1e2c42,
      roughness: 0.5,
      metalness: 0.06,
      clearcoat: 0.14,
      clearcoatRoughness: 0.45,
      side: THREE.DoubleSide,
    });
    const seamMat = new THREE.MeshPhysicalMaterial({
      color: 0x26354d,
      roughness: 0.45,
      metalness: 0.04,
      transparent: true,
      opacity: 0.88,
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
        },
      });
      texture.needsUpdate = true;
      if (cancelPaint) disposers.push(cancelPaint);
    }

    const topMat = new THREE.MeshPhysicalMaterial({
      map: texture,
      roughness: 0.86,
      metalness: 0.02,
      sheen: 0.25,
      sheenRoughness: 0.85,
      sheenColor: new THREE.Color(0xdfd5c2),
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
  const baseRotY = isPlaymat ? -0.18 : -0.28;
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
    renderer.domElement.setPointerCapture(event.pointerId);
    renderer.domElement.style.cursor = "grabbing";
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
  };
  const endDrag = (): void => {
    dragging = false;
    renderer.domElement.style.cursor = "grab";
  };
  renderer.domElement.addEventListener("pointerdown", onPointerDown);
  renderer.domElement.addEventListener("pointermove", onPointerMove);
  renderer.domElement.addEventListener("pointerup", endDrag);
  renderer.domElement.addEventListener("pointercancel", endDrag);

  const resizeObserver = new ResizeObserver((entries) => {
    const entry = entries[0];
    if (!entry) return;
    const w = Math.max(Math.round(entry.contentRect.width), 120);
    const h = Math.max(Math.round(entry.contentRect.height) || height, 100);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h);
  });
  resizeObserver.observe(container);

  let raf = 0;
  let disposed = false;
  const startTime = performance.now();

  const tick = (now: number): void => {
    if (disposed) return;
    raf = window.requestAnimationFrame(tick);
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
    pivot.rotation.set(rotX, rotY, 0);
    renderer.render(scene, camera);
  };
  raf = window.requestAnimationFrame(tick);

  return {
    dispose: () => {
      disposed = true;
      window.cancelAnimationFrame(raf);
      resizeObserver.disconnect();
      renderer.domElement.removeEventListener("pointerdown", onPointerDown);
      renderer.domElement.removeEventListener("pointermove", onPointerMove);
      renderer.domElement.removeEventListener("pointerup", endDrag);
      renderer.domElement.removeEventListener("pointercancel", endDrag);
      for (const fn of disposers) fn();
      renderer.dispose();
      renderer.domElement.remove();
    },
  };
}
