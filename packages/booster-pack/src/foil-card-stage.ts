import { FOIL_FRAGMENT_SHADER } from "./foil-material";
import {
  recordFoilStageCreated,
  recordFoilStageDisposed,
  recordFoilStagePoolReuse,
} from "./foil-stage-diagnostics";
import * as THREE from "three";
import { sharedWebGLStudio, type LiveStudioEntry } from "@spellwake/stage-3d";
import {
  CARD_FACE_Z_OFFSET,
  CARD_H,
  FOIL_VERTEX_SHADER,
  STOCK_EDGE_HEX,
  acquireTablePrint,
  bakedCpuCache,
  bindCard,
  bindFinish,
  buildCardTextures,
  buildTexturesFromCpuMaps,
  createCardGeometry,
  createCardStockGeometry,
  createUniforms,
  frameIndex,
  loadFinish,
  wearTierLevel,
  type BakedCardMaps,
  type CardBorderColor,
  type CardWearTierId,
  type FoilCardHandle,
  type FoilFinishId,
  type FoilMaps,
  type NeonInkColor,
  type OriginalFoilFrame,
  type PatternFoilKind,
  type PhysicalMenuCardHandle,
  type TablePrint,
  type Uniforms,
} from "./table-foil-print";

export {
  acquireTablePrint,
  type CardBorderColor,
  type CardWearTierId,
  type FoilCardHandle,
  type FoilFinishId,
  type NeonInkColor,
  type OriginalFoilFrame,
  type PatternFoilKind,
  type PhysicalMenuCardHandle,
  type TablePrint,
};

export type PhysicalMenuCardStageOptions = {
  url: string;
  /** Optional back-face URL for double-faced cards (true 180° physical 3D flip). */
  backUrl?: string | null;
  /** Optional already-decoded front image element to avoid duplicate decoding. */
  frontImage?: HTMLImageElement | null;
  /** Optional already-decoded back image element to avoid duplicate decoding. */
  backImage?: HTMLImageElement | null;
  finish?: FoilFinishId;
  originalFrame?: OriginalFoilFrame;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  squareCorners?: boolean;
  serialNumber?: string | null;
  wearTier?: CardWearTierId | null;
  wearSeed?: number;
  /** Initial double-faced card orientation (true = back face facing camera). */
  flipped?: boolean;
  /** Explicit reduced-motion override synchronized with UI motion preferences. */
  reducedMotion?: boolean;
  canvasClassName?: string;
  /**
   * `"shimmer"` (default) keeps a gentle idle breathing sweep on hero foils;
   * `"hover-only"` sleeps at 0 FPS once settled and wakes on hover/tilt.
   */
  idleMotion?: "shimmer" | "hover-only";
  onReady?: () => void;
  onError?: () => void;
};

export type MenuCardStagePoolStats = {
  scenesCreated: number;
  camerasCreated: number;
  geometriesCreated: number;
  materialsCreated: number;
  slotsCreated: number;
  slotsInPool: number;
  activeSlots: number;
  poolReuses: number;
  activeCardTextures: number;
  texturesCreated: number;
  texturesDisposed: number;
  staleFaceClears: number;
};

export type MenuCardStageStudioLike = {
  getRenderer: () => THREE.WebGLRenderer | null;
  registerLive: (entry: LiveStudioEntry) => () => void;
  renderAndBlit: (
    scene: THREE.Scene,
    camera: THREE.PerspectiveCamera,
    targetCanvas: HTMLCanvasElement,
    width: number,
    height: number,
    dpr: number,
    exposure?: number,
  ) => boolean;
  wake: () => void;
};

export type PhysicalMenuCardStageDeps = {
  studio?: MenuCardStageStudioLike;
  loadFinishFn?: (
    finish: FoilFinishId,
    pattern: PatternFoilKind,
  ) => Promise<FoilMaps | null> | FoilMaps | null;
  loadFaceBakedFn?: (
    url: string,
    maxAnisotropy: number,
    borderColor: CardBorderColor,
    serialNumber: string | null | undefined,
    preloadedImg: HTMLImageElement | null | undefined,
  ) => Promise<BakedCardMaps> | BakedCardMaps;
  now?: () => number;
};

type SharedCardGeometries = {
  roundFace: THREE.ShapeGeometry;
  squareFace: THREE.ShapeGeometry;
  roundStock: THREE.ExtrudeGeometry;
  squareStock: THREE.ExtrudeGeometry;
};

type CardGeometryRig = {
  group: THREE.Group;
  frontMesh: THREE.Mesh;
  backMesh: THREE.Mesh;
  stockMesh: THREE.Mesh;
};

type PooledCardStageSlot = {
  readonly id: number;
  readonly contextGen: number;
  readonly scene: THREE.Scene;
  readonly camera: THREE.PerspectiveCamera;
  readonly tiltGroup: THREE.Group;
  readonly flipGroup: THREE.Group;
  readonly roundRig: CardGeometryRig;
  readonly squareRig: CardGeometryRig;
  readonly frontUniforms: Uniforms;
  readonly backUniforms: Uniforms;
  readonly frontMaterial: THREE.ShaderMaterial;
  readonly backMaterial: THREE.ShaderMaterial;
  readonly stockMaterial: THREE.MeshStandardMaterial;
  readonly displayCanvas: HTMLCanvasElement;
  compiled: boolean;
  compilePromise: Promise<void> | null;
};

const MAX_POOLED_SLOTS = 8;
const STAGE_FOV_DEG = 28;
// Analytic 1:1 framing with the 2D card frame underneath (`foilCanvasHost` has
// `inset: -16%`, so the canvas is 1.32x the card box). Keeps 2D->3D handoff
// pixel-exact with zero zoom pop while leaving full margin for +-16deg tilt
// and 180deg physical DFC flips.
const CANVAS_INSET_SCALE = 1.32;
const REST_CAMERA_Z =
  (CARD_H * CANVAS_INSET_SCALE) / (2 * Math.tan((STAGE_FOV_DEG * Math.PI) / 360)) +
  CARD_FACE_Z_OFFSET;
const IDLE_FOIL_FRAME_INTERVAL_MS = 30;

let sharedGeometries: SharedCardGeometries | null = null;
let poolContextGen = 0;
let nextSlotId = 1;
const stageSlotPool: PooledCardStageSlot[] = [];
const activeContextLossHandlers = new Set<() => void>();

const poolStats: MenuCardStagePoolStats = {
  scenesCreated: 0,
  camerasCreated: 0,
  geometriesCreated: 0,
  materialsCreated: 0,
  slotsCreated: 0,
  slotsInPool: 0,
  activeSlots: 0,
  poolReuses: 0,
  activeCardTextures: 0,
  texturesCreated: 0,
  texturesDisposed: 0,
  staleFaceClears: 0,
};

function getSharedCardGeometries(): SharedCardGeometries {
  if (sharedGeometries) return sharedGeometries;
  sharedGeometries = {
    roundFace: createCardGeometry(false),
    squareFace: createCardGeometry(true),
    roundStock: createCardStockGeometry(false),
    squareStock: createCardStockGeometry(true),
  };
  poolStats.geometriesCreated += 4;
  return sharedGeometries;
}

function createCardRig(
  faceGeo: THREE.ShapeGeometry,
  stockGeo: THREE.ExtrudeGeometry,
  frontMaterial: THREE.ShaderMaterial,
  backMaterial: THREE.ShaderMaterial,
  stockMaterial: THREE.MeshStandardMaterial,
): CardGeometryRig {
  const group = new THREE.Group();
  const frontMesh = new THREE.Mesh(faceGeo, frontMaterial);
  frontMesh.position.z = CARD_FACE_Z_OFFSET;
  frontMesh.visible = false;

  const backMesh = new THREE.Mesh(faceGeo, backMaterial);
  backMesh.position.z = -CARD_FACE_Z_OFFSET;
  backMesh.rotation.y = Math.PI;
  backMesh.visible = false;

  const stockMesh = new THREE.Mesh(stockGeo, stockMaterial);
  stockMesh.visible = false;

  group.add(stockMesh, frontMesh, backMesh);
  return { group, frontMesh, backMesh, stockMesh };
}

function clearUniformTextures(uniforms: Uniforms): void {
  uniforms.uCardTex.value = null;
  uniforms.uMaskTex.value = null;
  uniforms.uNormalTex.value = null;
  uniforms.uField.value = null;
  uniforms.uSpectrum.value = null;
  uniforms.uPatternTex.value = null;
  uniforms.uFinish.value = 0;
  uniforms.uTiltX.value = 0;
  uniforms.uTiltY.value = 0;
  uniforms.uHasSerial.value = 0;
  uniforms.uOriginalFrame.value = 0;
  uniforms.uWearLevel.value = 0;
  uniforms.uWearSeed.value = 0;
}

function clearDisplayCanvas(canvas: HTMLCanvasElement): void {
  const ctx = canvas.getContext("2d");
  if (ctx) {
    ctx.clearRect(0, 0, canvas.width, canvas.height);
  }
}

function createPooledStageSlot(renderer: THREE.WebGLRenderer): PooledCardStageSlot {
  const geos = getSharedCardGeometries();

  const scene = new THREE.Scene();
  poolStats.scenesCreated += 1;

  // Lightweight studio lighting for the physical beveled cardstock edge.
  const ambient = new THREE.AmbientLight(0xffffff, 0.58);
  const keyLight = new THREE.DirectionalLight(0xfff5e4, 1.45);
  keyLight.position.set(2.0, 2.5, 4.0);
  const rimLight = new THREE.DirectionalLight(0xb8d4ff, 0.72);
  rimLight.position.set(-2.5, 1.2, 2.5);
  scene.add(ambient, keyLight, rimLight);

  const camera = new THREE.PerspectiveCamera(STAGE_FOV_DEG, 63 / 88, 0.1, 20);
  camera.position.set(0, 0, REST_CAMERA_Z);
  poolStats.camerasCreated += 1;

  const frontUniforms = createUniforms();
  const backUniforms = createUniforms();
  const frontMaterial = new THREE.ShaderMaterial({
    vertexShader: FOIL_VERTEX_SHADER,
    fragmentShader: FOIL_FRAGMENT_SHADER,
    uniforms: frontUniforms,
    side: THREE.FrontSide,
    transparent: true,
  });
  const backMaterial = new THREE.ShaderMaterial({
    vertexShader: FOIL_VERTEX_SHADER,
    fragmentShader: FOIL_FRAGMENT_SHADER,
    uniforms: backUniforms,
    side: THREE.FrontSide,
    transparent: true,
  });
  const stockMaterial = new THREE.MeshStandardMaterial({
    color: STOCK_EDGE_HEX.black,
    roughness: 0.42,
    metalness: 0.12,
  });
  poolStats.materialsCreated += 3;

  const tiltGroup = new THREE.Group();
  const flipGroup = new THREE.Group();
  const roundRig = createCardRig(
    geos.roundFace,
    geos.roundStock,
    frontMaterial,
    backMaterial,
    stockMaterial,
  );
  const squareRig = createCardRig(
    geos.squareFace,
    geos.squareStock,
    frontMaterial,
    backMaterial,
    stockMaterial,
  );
  squareRig.group.visible = false;
  flipGroup.add(roundRig.group, squareRig.group);
  tiltGroup.add(flipGroup);
  scene.add(tiltGroup);

  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";

  const compiled = typeof renderer.compileAsync !== "function";
  const slot: PooledCardStageSlot = {
    id: nextSlotId++,
    contextGen: poolContextGen,
    scene,
    camera,
    tiltGroup,
    flipGroup,
    roundRig,
    squareRig,
    frontUniforms,
    backUniforms,
    frontMaterial,
    backMaterial,
    stockMaterial,
    displayCanvas,
    compiled,
    compilePromise: null,
  };

  if (!compiled) {
    slot.compilePromise = renderer
      .compileAsync(scene, camera)
      .then(
        () => {
          slot.compiled = true;
        },
        () => {
          slot.compiled = true;
        },
      );
  }

  poolStats.slotsCreated += 1;
  return slot;
}

function disposePooledSlotResources(slot: PooledCardStageSlot): void {
  clearUniformTextures(slot.frontUniforms);
  clearUniformTextures(slot.backUniforms);
  slot.frontMaterial.dispose();
  slot.backMaterial.dispose();
  slot.stockMaterial.dispose();
  clearDisplayCanvas(slot.displayCanvas);
  slot.displayCanvas.remove();
}

function resetSlotForPool(slot: PooledCardStageSlot): void {
  clearUniformTextures(slot.frontUniforms);
  clearUniformTextures(slot.backUniforms);
  slot.tiltGroup.rotation.set(0, 0, 0);
  slot.tiltGroup.position.set(0, 0, 0);
  slot.tiltGroup.scale.set(1, 1, 1);
  slot.flipGroup.rotation.set(0, 0, 0);
  slot.roundRig.frontMesh.visible = false;
  slot.roundRig.backMesh.visible = false;
  slot.roundRig.stockMesh.visible = false;
  slot.squareRig.frontMesh.visible = false;
  slot.squareRig.backMesh.visible = false;
  slot.squareRig.stockMesh.visible = false;
  slot.roundRig.group.visible = true;
  slot.squareRig.group.visible = false;
  slot.stockMaterial.color.setHex(STOCK_EDGE_HEX.black);
  clearDisplayCanvas(slot.displayCanvas);
  slot.displayCanvas.className = "";
  slot.displayCanvas.remove();
  poolStats.staleFaceClears += 1;
}

function acquireStageSlot(renderer: THREE.WebGLRenderer): {
  slot: PooledCardStageSlot;
  reused: boolean;
} {
  while (stageSlotPool.length > 0) {
    const candidate = stageSlotPool.pop()!;
    poolStats.slotsInPool = stageSlotPool.length;
    if (candidate.contextGen !== poolContextGen) {
      disposePooledSlotResources(candidate);
      continue;
    }
    poolStats.poolReuses += 1;
    poolStats.activeSlots += 1;
    recordFoilStagePoolReuse();
    return { slot: candidate, reused: true };
  }
  const slot = createPooledStageSlot(renderer);
  poolStats.activeSlots += 1;
  recordFoilStageCreated();
  return { slot, reused: false };
}

function releaseStageSlot(slot: PooledCardStageSlot): void {
  resetSlotForPool(slot);
  poolStats.activeSlots = Math.max(0, poolStats.activeSlots - 1);
  recordFoilStageDisposed();
  if (
    slot.contextGen === poolContextGen &&
    stageSlotPool.length < MAX_POOLED_SLOTS
  ) {
    stageSlotPool.push(slot);
    poolStats.slotsInPool = stageSlotPool.length;
  } else {
    disposePooledSlotResources(slot);
  }
}

function invalidatePooledMenuStages(): void {
  poolContextGen += 1;
  // Notify active mounted handles first so they deactivate cleanly before
  // shared immutable geometries are disposed.
  const handlers = Array.from(activeContextLossHandlers);
  activeContextLossHandlers.clear();
  for (const onLost of handlers) {
    try {
      onLost();
    } catch {
      // Isolate per-handle errors during context restore.
    }
  }
  while (stageSlotPool.length > 0) {
    const slot = stageSlotPool.pop()!;
    disposePooledSlotResources(slot);
  }
  poolStats.slotsInPool = 0;
  if (sharedGeometries) {
    sharedGeometries.roundFace.dispose();
    sharedGeometries.squareFace.dispose();
    sharedGeometries.roundStock.dispose();
    sharedGeometries.squareStock.dispose();
    sharedGeometries = null;
  }
}

/** Snapshot of pooled menu 3D stage allocations and active resource counts. */
export function getMenuCardStagePoolStats(): MenuCardStagePoolStats {
  return { ...poolStats };
}

/** Dispose pooled slots and reset pool counters (deterministic unit/soak test helper). */
export function resetMenuCardStagePoolForTests(): void {
  invalidatePooledMenuStages();
  poolStats.scenesCreated = 0;
  poolStats.camerasCreated = 0;
  poolStats.geometriesCreated = 0;
  poolStats.materialsCreated = 0;
  poolStats.slotsCreated = 0;
  poolStats.slotsInPool = 0;
  poolStats.activeSlots = 0;
  poolStats.poolReuses = 0;
  poolStats.activeCardTextures = 0;
  poolStats.texturesCreated = 0;
  poolStats.texturesDisposed = 0;
  poolStats.staleFaceClears = 0;
}

function trackBakedTexturesCreated(baked: BakedCardMaps): BakedCardMaps {
  poolStats.texturesCreated += 3;
  poolStats.activeCardTextures += 3;
  return baked;
}

function disposeBakedMaps(baked: BakedCardMaps | null): void {
  if (!baked) return;
  baked.cardTex.dispose();
  baked.maskTex.dispose();
  baked.normalTex.dispose();
  poolStats.texturesDisposed += 3;
  poolStats.activeCardTextures = Math.max(0, poolStats.activeCardTextures - 3);
}

function defaultReducedMotion(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") {
    return false;
  }
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/**
 * Unified pooled 3D physical card stage for all non-match menu surfaces
 * (Collection, Deck/Cube Builder, Draft, Pack Opening, Trade, Market,
 * Predictions, Custom Cards, Events, and League).
 *
 * Supports BOTH foil and non-foil physical cards with shared pooled Three.js
 * scenes, cameras, beveled/rounded/square cardstock geometries, materials,
 * front/back 180° physical DFC rotation, wear, borders, serial plaques, and
 * zero stale-face bleed across pool reuse.
 */
export function mountPhysicalMenuCardStage(
  host: HTMLElement,
  options: PhysicalMenuCardStageOptions,
  deps?: PhysicalMenuCardStageDeps,
): PhysicalMenuCardHandle | null {
  const studio: MenuCardStageStudioLike = deps?.studio ?? sharedWebGLStudio;
  const sharedRenderer = studio.getRenderer();
  if (!sharedRenderer) return null;

  const nowFn = deps?.now ?? (() => performance.now());
  const loadFinishImpl =
    deps?.loadFinishFn ??
    ((finish: FoilFinishId, pattern: PatternFoilKind) =>
      loadFinish(finish, pattern));

  const { slot } = acquireStageSlot(sharedRenderer);
  let disposed = false;

  let currentFinish: FoilFinishId = options.finish ?? "nonfoil";
  let currentNeon: NeonInkColor = options.neonColor ?? "pink";
  let currentPattern: PatternFoilKind = options.patternKind ?? "mana_foil";
  const borderColor: CardBorderColor = options.borderColor ?? "black";
  const squareCorners = Boolean(options.squareCorners);
  let currentWearLevel = wearTierLevel(options.wearTier);
  let currentWearSeed = options.wearSeed ?? 0;
  let reducedMotion = options.reducedMotion ?? defaultReducedMotion();

  let targetX = 0;
  let targetY = 0;
  let hovering = false;
  let curX = 0;
  let curY = 0;
  let flipAngleRad = options.flipped ? Math.PI : 0;
  let flipLiftZ = 0;

  const dpr = Math.min(
    (typeof window !== "undefined" ? window.devicePixelRatio : 1) || 1,
    2,
  );
  let curWidth = Math.max(180, host.clientWidth || 268);
  let curHeight = Math.max(
    180,
    host.clientHeight || Math.round((curWidth * 88) / 63),
  );

  const displayCanvas = slot.displayCanvas;
  clearDisplayCanvas(displayCanvas);
  displayCanvas.className = options.canvasClassName ?? "";
  host.appendChild(displayCanvas);

  const activeRig = squareCorners ? slot.squareRig : slot.roundRig;
  slot.roundRig.group.visible = !squareCorners;
  slot.squareRig.group.visible = squareCorners;
  slot.stockMaterial.color.setHex(STOCK_EDGE_HEX[borderColor]);
  slot.camera.aspect = curWidth / Math.max(1, curHeight);
  slot.camera.position.set(0, 0, REST_CAMERA_Z);
  slot.camera.updateProjectionMatrix();

  const applyStaticUniforms = (uniforms: Uniforms): void => {
    uniforms.uOriginalFrame.value = frameIndex(options.originalFrame);
    uniforms.uWearLevel.value = currentWearLevel;
    uniforms.uWearSeed.value = currentWearSeed;
  };
  applyStaticUniforms(slot.frontUniforms);
  applyStaticUniforms(slot.backUniforms);

  const start = nowFn();
  let lastRenderMs = start;
  let settling = false;
  const passiveShimmer = (options.idleMotion ?? "shimmer") === "shimmer";

  let frontBaked: BakedCardMaps | null = null;
  let backBaked: BakedCardMaps | null = null;
  let backLoadFailed = false;
  let contextInvalidated = false;
  let maps: FoilMaps | null = null;
  let hasNotifiedReady = false;
  let finishReady = false;
  let loadedFrontUrl = "";
  let loadedBackUrl = "";
  let currentBackUrl = options.backUrl?.trim() || null;

  const handleContextInvalidated = (): void => {
    if (disposed || contextInvalidated) return;
    contextInvalidated = true;
    clearDisplayCanvas(displayCanvas);
    options.onError?.();
  };
  activeContextLossHandlers.add(handleContextInvalidated);

  const isContextValid = (): boolean =>
    !disposed && !contextInvalidated && slot.contextGen === poolContextGen;

  const isVisibleFaceReady = (): boolean => {
    const showingBack = Math.abs(flipAngleRad) > Math.PI * 0.5;
    if (showingBack && currentBackUrl) {
      return Boolean(backBaked);
    }
    return Boolean(frontBaked);
  };

  const syncRigVisibility = (): void => {
    activeRig.frontMesh.visible = Boolean(frontBaked);
    activeRig.backMesh.visible = Boolean(backBaked);
    activeRig.stockMesh.visible = Boolean(frontBaked || backBaked);
  };

  const syncUniformTiltAndLights = (
    uniforms: Uniforms,
    sweep: number,
  ): void => {
    uniforms.uTiltX.value = curX;
    uniforms.uTiltY.value = curY;
    uniforms.uLight1.value.set(
      Math.sin(sweep * 1.1) * 2.2 + 0.8,
      2.1 + curX * 1.2,
      2.8,
    );
  };

  const renderFrame = (now: number): void => {
    if (
      !isContextValid() ||
      !slot.compiled ||
      !finishReady ||
      !isVisibleFaceReady()
    ) {
      return;
    }
    const dtSec = Math.min(Math.max((now - lastRenderMs) * 0.001, 0.001), 0.1);
    lastRenderMs = now;
    const t = (now - start) * 0.001;
    const isNonfoil = !maps;
    const allowIdleOscillation = !reducedMotion && !isNonfoil && passiveShimmer;
    const idleX = allowIdleOscillation ? Math.sin(t * 0.85) * 0.14 : 0;
    const idleY = allowIdleOscillation ? Math.cos(t * 0.65) * 0.22 : 0;
    const desiredX = reducedMotion ? 0 : hovering ? targetX : idleX;
    const desiredY = reducedMotion ? 0 : hovering ? targetY : idleY;

    const damp = reducedMotion ? 1 : 1 - Math.exp(-7.5 * dtSec);
    curX += (desiredX - curX) * damp;
    curY += (desiredY - curY) * damp;

    if (
      !allowIdleOscillation &&
      !hovering &&
      Math.abs(desiredX - curX) < 0.0015 &&
      Math.abs(desiredY - curY) < 0.0015
    ) {
      curX = desiredX;
      curY = desiredY;
      settling = false;
    }

    slot.tiltGroup.rotation.x = curX * 0.22;
    slot.tiltGroup.rotation.y = curY * 0.28;
    slot.tiltGroup.position.z = flipLiftZ;
    slot.flipGroup.rotation.y = flipAngleRad;

    const sweep = allowIdleOscillation
      ? curY * 1.2 + Math.sin(t * 0.7) * 0.35
      : curY * 1.2 + 0.2;
    syncUniformTiltAndLights(slot.frontUniforms, sweep);
    syncUniformTiltAndLights(slot.backUniforms, sweep);
    syncRigVisibility();

    studio.renderAndBlit(
      slot.scene,
      slot.camera,
      displayCanvas,
      curWidth,
      curHeight,
      // Preserve fine ink and glints during hover/zoom scale-ups, bounded by 2x.
      Math.min(2, Math.max(dpr, 512 / curWidth)),
      1.0,
    );
  };

  const unregisterLive = studio.registerLive({
    id: `physical-card:${slot.id}:${Math.random().toString(36).slice(2)}`,
    isActive: () =>
      isContextValid() &&
      slot.compiled &&
      finishReady &&
      hasNotifiedReady &&
      !reducedMotion &&
      ((passiveShimmer && maps !== null) || hovering || settling),
    render: (_renderer, now) => {
      if (maps && !hovering && now - lastRenderMs < IDLE_FOIL_FRAME_INTERVAL_MS) {
        return;
      }
      renderFrame(now);
    },
  });

  let resizeObserver: ResizeObserver | null = null;
  if (typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver((entries) => {
      if (disposed) return;
      const rect = entries[0]?.contentRect;
      if (!rect || rect.width < 16 || rect.height < 16) return;
      curWidth = Math.round(rect.width);
      curHeight = Math.round(rect.height);
      slot.camera.aspect = curWidth / curHeight;
      slot.camera.updateProjectionMatrix();
      if (slot.compiled && finishReady && isVisibleFaceReady()) {
        renderFrame(nowFn());
      }
      if (!reducedMotion) studio.wake();
    });
    resizeObserver.observe(host);
  }

  const present = (): void => {
    if (
      !isContextValid() ||
      !slot.compiled ||
      !finishReady ||
      !isVisibleFaceReady()
    ) {
      return;
    }
    settling = !reducedMotion;
    renderFrame(nowFn());
    if (!hasNotifiedReady) {
      hasNotifiedReady = true;
      options.onReady?.();
    }
    if (!reducedMotion) studio.wake();
  };

  if (!slot.compiled && slot.compilePromise) {
    void slot.compilePromise.then(() => {
      if (!disposed) present();
    });
  }

  let finishGen = 0;
  const applyFinishSyncOrAsync = (): void => {
    const gen = ++finishGen;
    maps?.release();
    maps = null;
    bindFinish(
      slot.frontUniforms,
      null,
      currentFinish,
      currentNeon,
      currentPattern,
    );
    bindFinish(
      slot.backUniforms,
      null,
      currentFinish,
      currentNeon,
      currentPattern,
    );

    if (currentFinish === "nonfoil") {
      finishReady = true;
      present();
      return;
    }

    finishReady = false;
    const pendingOrResult = loadFinishImpl(currentFinish, currentPattern);
    const finalize = (next: FoilMaps | null): void => {
      if (disposed || gen !== finishGen) {
        next?.release();
        return;
      }
      maps = next;
      bindFinish(
        slot.frontUniforms,
        maps,
        currentFinish,
        currentNeon,
        currentPattern,
      );
      bindFinish(
        slot.backUniforms,
        maps,
        currentFinish,
        currentNeon,
        currentPattern,
      );
      finishReady = true;
      present();
    };

    if (
      pendingOrResult &&
      typeof (pendingOrResult as Promise<FoilMaps | null>).then === "function"
    ) {
      void (pendingOrResult as Promise<FoilMaps | null>).then(
        finalize,
        (error) => {
          if (!disposed && gen === finishGen) {
            clearDisplayCanvas(displayCanvas);
            console.error("Could not load foil", currentFinish, error);
            options.onError?.();
          }
        },
      );
    } else {
      finalize(pendingOrResult as FoilMaps | null);
    }
  };

  let frontLoadGen = 0;
  let backLoadGen = 0;
  let activeFrontImg: HTMLImageElement | null = null;
  let activeBackImg: HTMLImageElement | null = null;

  const clearFaceBakedMaps = (side: "front" | "back"): void => {
    const uniforms =
      side === "front" ? slot.frontUniforms : slot.backUniforms;
    const prev = side === "front" ? frontBaked : backBaked;
    if (side === "front") {
      frontBaked = null;
    } else {
      backBaked = null;
    }
    uniforms.uCardTex.value = null;
    uniforms.uMaskTex.value = null;
    uniforms.uNormalTex.value = null;
    disposeBakedMaps(prev);
    syncRigVisibility();
    const showingBack = Math.abs(flipAngleRad) > Math.PI * 0.5;
    if (
      (side === "front" && !showingBack) ||
      (side === "back" && showingBack)
    ) {
      clearDisplayCanvas(displayCanvas);
    }
  };

  const applyFaceBakedMaps = (
    side: "front" | "back",
    nextBaked: BakedCardMaps,
  ): void => {
    const uniforms =
      side === "front" ? slot.frontUniforms : slot.backUniforms;
    const prev = side === "front" ? frontBaked : backBaked;
    if (side === "front") {
      frontBaked = nextBaked;
    } else {
      backBaked = nextBaked;
    }
    bindCard(uniforms, nextBaked, borderColor, side === "front" ? options.serialNumber : null);
    disposeBakedMaps(prev);
    syncRigVisibility();
    present();
  };

  const loadFaceUrl = (
    side: "front" | "back",
    nextUrl: string | null,
    preloadedImg?: HTMLImageElement | null,
  ): void => {
    if (disposed) return;
    const normalized = nextUrl?.trim() || null;
    const currentLoaded = side === "front" ? loadedFrontUrl : loadedBackUrl;
    if (side === "back") {
      currentBackUrl = normalized;
    }
    if (!normalized) {
      if (side === "front") {
        frontLoadGen += 1;
        loadedFrontUrl = "";
        if (activeFrontImg) {
          activeFrontImg.onload = null;
          activeFrontImg.onerror = null;
          activeFrontImg.src = "";
          activeFrontImg = null;
        }
        clearFaceBakedMaps("front");
      } else {
        backLoadGen += 1;
        loadedBackUrl = "";
        if (activeBackImg) {
          activeBackImg.onload = null;
          activeBackImg.onerror = null;
          activeBackImg.src = "";
          activeBackImg = null;
        }
        clearFaceBakedMaps("back");
      }
      return;
    }
    if (normalized === currentLoaded && (side === "front" ? frontBaked : backBaked)) {
      return;
    }

    const gen = side === "front" ? ++frontLoadGen : ++backLoadGen;
    const prevImg = side === "front" ? activeFrontImg : activeBackImg;
    if (prevImg) {
      prevImg.onload = null;
      prevImg.onerror = null;
      prevImg.src = "";
    }
    if (side === "front") {
      activeFrontImg = null;
      loadedFrontUrl = "";
    } else {
      activeBackImg = null;
      loadedBackUrl = "";
      backLoadFailed = false;
    }

    // Immediately clear prior card textures so an in-flight or failed swap
    // can never retain a stale face from the previous card.
    if (side === "front" ? frontBaked : backBaked) {
      clearFaceBakedMaps(side);
    }

    const handleSideLoadFailure = (): void => {
      if (side === "front") {
        loadedFrontUrl = "";
        clearFaceBakedMaps("front");
        options.onError?.();
      } else {
        loadedBackUrl = "";
        backLoadFailed = true;
        clearFaceBakedMaps("back");
        if (Math.abs(flipAngleRad) > Math.PI * 0.5) {
          clearDisplayCanvas(displayCanvas);
          options.onError?.();
        }
      }
    };

    const serialForFace = side === "front" ? options.serialNumber : null;
    const maxAnisotropy = sharedRenderer.capabilities.getMaxAnisotropy();

    if (deps?.loadFaceBakedFn) {
      const resultOrPromise = deps.loadFaceBakedFn(
        normalized,
        maxAnisotropy,
        borderColor,
        serialForFace,
        preloadedImg,
      );
      const commit = (baked: BakedCardMaps): void => {
        const currentGen = side === "front" ? frontLoadGen : backLoadGen;
        if (disposed || gen !== currentGen) {
          baked.cardTex.dispose();
          baked.maskTex.dispose();
          baked.normalTex.dispose();
          return;
        }
        if (side === "front") loadedFrontUrl = normalized;
        else {
          loadedBackUrl = normalized;
          backLoadFailed = false;
        }
        applyFaceBakedMaps(side, trackBakedTexturesCreated(baked));
      };
      const fail = (): void => {
        const currentGen = side === "front" ? frontLoadGen : backLoadGen;
        if (disposed || gen !== currentGen) return;
        handleSideLoadFailure();
      };
      if (
        typeof (resultOrPromise as Promise<BakedCardMaps>).then === "function"
      ) {
        void (resultOrPromise as Promise<BakedCardMaps>).then(commit, fail);
      } else {
        commit(resultOrPromise as BakedCardMaps);
      }
      return;
    }

    const cacheKey = `${normalized}|${borderColor}|${serialForFace ?? ""}`;
    const cached = bakedCpuCache.get(cacheKey);
    if (cached) {
      if (side === "front") loadedFrontUrl = normalized;
      else {
        loadedBackUrl = normalized;
        backLoadFailed = false;
      }
      bakedCpuCache.delete(cacheKey);
      bakedCpuCache.set(cacheKey, cached);
      applyFaceBakedMaps(
        side,
        trackBakedTexturesCreated(
          buildTexturesFromCpuMaps(cached, maxAnisotropy),
        ),
      );
      return;
    }

    // Reuse an already-decoded HTMLImageElement from CardFace to avoid a
    // duplicate image download/decode on mount, verifying its src matches so
    // a recycled DOM <img> can never supply stale pixels from a prior card.
    const preloadedSrc = preloadedImg?.getAttribute?.("src") ?? preloadedImg?.src ?? "";
    if (
      preloadedImg &&
      preloadedImg.complete &&
      preloadedImg.naturalWidth > 0 &&
      preloadedSrc === normalized
    ) {
      try {
        const baked = trackBakedTexturesCreated(
          buildCardTextures(
            preloadedImg,
            maxAnisotropy,
            borderColor,
            serialForFace,
            cacheKey,
          ),
        );
        if (side === "front") loadedFrontUrl = normalized;
        else {
          loadedBackUrl = normalized;
          backLoadFailed = false;
        }
        applyFaceBakedMaps(side, baked);
        return;
      } catch {
        // Fall through to CORS-enabled Image load if preloadedImg was tainted.
      }
    }

    const img = new Image();
    if (side === "front") activeFrontImg = img;
    else activeBackImg = img;
    const isLocalBlobOrData =
      normalized.startsWith("blob:") || normalized.startsWith("data:");
    if (!isLocalBlobOrData) {
      img.crossOrigin = "anonymous";
    }
    img.decoding = "async";
    img.onload = () => {
      if (side === "front" && activeFrontImg === img) activeFrontImg = null;
      if (side === "back" && activeBackImg === img) activeBackImg = null;
      const currentGen = side === "front" ? frontLoadGen : backLoadGen;
      if (disposed || gen !== currentGen) return;
      try {
        const nextBaked = trackBakedTexturesCreated(
          buildCardTextures(
            img,
            maxAnisotropy,
            borderColor,
            serialForFace,
            cacheKey,
          ),
        );
        if (side === "front") loadedFrontUrl = normalized;
        else {
          loadedBackUrl = normalized;
          backLoadFailed = false;
        }
        applyFaceBakedMaps(side, nextBaked);
      } catch (error) {
        handleSideLoadFailure();
        console.error("Could not prepare card textures", error);
      }
    };
    img.onerror = () => {
      if (side === "front" && activeFrontImg === img) activeFrontImg = null;
      if (side === "back" && activeBackImg === img) activeBackImg = null;
      const currentGen = side === "front" ? frontLoadGen : backLoadGen;
      if (disposed || gen !== currentGen) return;
      handleSideLoadFailure();
    };
    img.src = normalized;
  };

  applyFinishSyncOrAsync();
  loadFaceUrl("front", options.url, options.frontImage);
  if (currentBackUrl) {
    loadFaceUrl("back", currentBackUrl, options.backImage);
  }

  return {
    setUrl: (nextUrl: string) => {
      loadFaceUrl("front", nextUrl);
    },
    setBackUrl: (nextBackUrl: string | null) => {
      loadFaceUrl("back", nextBackUrl);
    },
    setFinish: (
      next: FoilFinishId,
      extra?: { neonColor?: NeonInkColor; patternKind?: PatternFoilKind },
    ) => {
      if (disposed) return;
      const neon = extra?.neonColor ?? currentNeon;
      const pattern = extra?.patternKind ?? currentPattern;
      if (
        next === currentFinish &&
        neon === currentNeon &&
        pattern === currentPattern
      ) {
        return;
      }
      currentFinish = next;
      currentNeon = neon;
      currentPattern = pattern;
      applyFinishSyncOrAsync();
    },
    setPointer: (x: number, y: number, isHovering: boolean) => {
      if (disposed) return;
      if (reducedMotion) {
        targetX = 0;
        targetY = 0;
        curX = 0;
        curY = 0;
        hovering = false;
        settling = false;
        if (slot.compiled && finishReady && isVisibleFaceReady()) {
          renderFrame(nowFn());
        }
        return;
      }
      targetX = x;
      targetY = y;
      hovering = isHovering;
      settling = true;
      studio.wake();
    },
    setFlipPose: (angleRad: number, liftZ = 0) => {
      if (!isContextValid()) return;
      const effectiveLiftZ = reducedMotion ? 0 : liftZ;
      if (angleRad === flipAngleRad && effectiveLiftZ === flipLiftZ) return;
      flipAngleRad = angleRad;
      flipLiftZ = effectiveLiftZ;
      const showingBack = Math.abs(flipAngleRad) > Math.PI * 0.5;
      if (showingBack && currentBackUrl && !backBaked) {
        // Never leave stale front-face pixels visible once rotated past 90°.
        clearDisplayCanvas(displayCanvas);
        if (backLoadFailed) {
          options.onError?.();
        }
        return;
      }
      if (slot.compiled && finishReady && isVisibleFaceReady()) {
        renderFrame(nowFn());
      }
    },
    setReducedMotion: (nextReducedMotion: boolean) => {
      if (!isContextValid() || nextReducedMotion === reducedMotion) return;
      reducedMotion = nextReducedMotion;
      if (reducedMotion) {
        targetX = 0;
        targetY = 0;
        curX = 0;
        curY = 0;
        hovering = false;
        settling = false;
        flipLiftZ = 0;
      }
      if (slot.compiled && finishReady && isVisibleFaceReady()) {
        renderFrame(nowFn());
      }
      if (!reducedMotion) studio.wake();
    },
    setWear: (wearTier?: CardWearTierId | null, wearSeed?: number) => {
      if (!isContextValid()) return;
      const nextWearLevel = wearTierLevel(wearTier);
      const nextWearSeed = wearSeed !== undefined ? wearSeed : currentWearSeed;
      if (
        nextWearLevel === currentWearLevel &&
        nextWearSeed === currentWearSeed
      ) {
        return;
      }
      currentWearLevel = nextWearLevel;
      currentWearSeed = nextWearSeed;
      slot.frontUniforms.uWearLevel.value = currentWearLevel;
      slot.frontUniforms.uWearSeed.value = currentWearSeed;
      slot.backUniforms.uWearLevel.value = currentWearLevel;
      slot.backUniforms.uWearSeed.value = currentWearSeed;
      if (slot.compiled && finishReady && isVisibleFaceReady()) {
        renderFrame(nowFn());
      }
    },
    dispose: () => {
      if (disposed) return;
      disposed = true;
      activeContextLossHandlers.delete(handleContextInvalidated);
      unregisterLive();
      resizeObserver?.disconnect();
      resizeObserver = null;
      frontLoadGen += 1;
      backLoadGen += 1;
      finishGen += 1;
      if (activeFrontImg) {
        activeFrontImg.onload = null;
        activeFrontImg.onerror = null;
        activeFrontImg.src = "";
        activeFrontImg = null;
      }
      if (activeBackImg) {
        activeBackImg.onload = null;
        activeBackImg.onerror = null;
        activeBackImg.src = "";
        activeBackImg = null;
      }
      disposeBakedMaps(frontBaked);
      frontBaked = null;
      disposeBakedMaps(backBaked);
      backBaked = null;
      maps?.release();
      maps = null;
      releaseStageSlot(slot);
    },
  };
}

/** Backwards-compatible alias backed by the shared pooled 3D menu card stage. */
export function mountFoilCardStage(
  host: HTMLElement,
  options: {
    url: string;
    finish: FoilFinishId;
    originalFrame?: OriginalFoilFrame;
    neonColor?: NeonInkColor;
    patternKind?: PatternFoilKind;
    borderColor?: CardBorderColor;
    squareCorners?: boolean;
    serialNumber?: string | null;
    backUrl?: string | null;
    frontImage?: HTMLImageElement | null;
    backImage?: HTMLImageElement | null;
    wearTier?: CardWearTierId | null;
    wearSeed?: number;
    flipped?: boolean;
    reducedMotion?: boolean;
    canvasClassName?: string;
    idleMotion?: "shimmer" | "hover-only";
    onReady?: () => void;
    onError?: () => void;
  },
  deps?: PhysicalMenuCardStageDeps,
): PhysicalMenuCardHandle | null {
  return mountPhysicalMenuCardStage(host, options, deps);
}

export type FoilCardStillOptions = {
  /** Uncached, full-resolution studio PNG. */
  printSize?: boolean;
  url: string;
  finish: FoilFinishId;
  originalFrame?: OriginalFoilFrame;
  neonColor?: NeonInkColor;
  patternKind?: PatternFoilKind;
  borderColor?: CardBorderColor;
  squareCorners?: boolean;
  serialNumber?: string | null;
};

type SharedStillRenderer = {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  roundMesh: THREE.Mesh;
  squareMesh: THREE.Mesh;
  uniforms: Uniforms;
  compilePromise: Promise<void>;
  compiled: boolean;
};

const STILL_W = 315;
const STILL_H = 440;
const STILL_CACHE_MAX = 200;

let sharedStill: SharedStillRenderer | null = null;
let sharedStillFailed = false;
const stillCache = new Map<string, string>();
const stillInFlight = new Map<string, Promise<string | null>>();

sharedWebGLStudio.onContextRestored(() => {
  invalidatePooledMenuStages();
  if (sharedStill) {
    if (sharedStill.roundMesh.material instanceof THREE.Material) {
      sharedStill.roundMesh.material.dispose();
    }
    sharedStill = null;
  }
  sharedStillFailed = false;
});

function getSharedStillRenderer(): SharedStillRenderer | null {
  if (sharedStill) return sharedStill;
  if (sharedStillFailed) return null;
  try {
    const renderer = sharedWebGLStudio.getRenderer();
    if (!renderer) {
      // Renderer may be transiently unavailable during context loss; do not permanently latch failure.
      return null;
    }

    const geos = getSharedCardGeometries();
    const scene = new THREE.Scene();
    const fovDeg = 28;
    const camera = new THREE.PerspectiveCamera(
      fovDeg,
      STILL_W / STILL_H,
      0.1,
      20,
    );
    const cameraZ = CARD_H / (2 * Math.tan((fovDeg * Math.PI) / 360));
    camera.position.set(0, 0, cameraZ);

    const uniforms = createUniforms();
    uniforms.uTiltX.value = 0.2;
    uniforms.uTiltY.value = 0.24;

    const material = new THREE.ShaderMaterial({
      vertexShader: FOIL_VERTEX_SHADER,
      fragmentShader: FOIL_FRAGMENT_SHADER,
      uniforms,
      transparent: true,
    });
    const roundMesh = new THREE.Mesh(geos.roundFace, material);
    const squareMesh = new THREE.Mesh(geos.squareFace, material);
    squareMesh.visible = false;
    scene.add(roundMesh);
    scene.add(squareMesh);

    const state: SharedStillRenderer = {
      renderer,
      scene,
      camera,
      roundMesh,
      squareMesh,
      uniforms,
      compilePromise: Promise.resolve(),
      compiled: typeof renderer.compileAsync !== "function",
    };
    if (!state.compiled) {
      state.compilePromise = renderer.compileAsync(scene, camera).then(
        () => {
          state.compiled = true;
        },
        () => {
          state.compiled = true;
        },
      );
    }

    sharedStill = state;
    return sharedStill;
  } catch {
    sharedStillFailed = true;
    return null;
  }
}

function loadImageCors(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

function stillCacheKey(options: FoilCardStillOptions): string {
  return [
    options.url,
    options.printSize ? "print" : "preview",
    options.finish,
    options.originalFrame ?? "",
    options.neonColor ?? "",
    options.patternKind ?? "",
    options.borderColor ?? "black",
    options.squareCorners ? "1" : "0",
    options.serialNumber ?? "",
  ].join("|");
}

/**
 * Renders a static grid-tile preview using the exact same WebGL2 18-treatment
 * GLSL foil shader as `mountPhysicalMenuCardStage`, sharing a single offscreen
 * WebGL2 context across the entire app and caching the result by card + treatment.
 */
export function renderFoilCardStill(
  options: FoilCardStillOptions,
): Promise<string | null> {
  const key = stillCacheKey(options);
  const cached = stillCache.get(key);
  if (cached) return Promise.resolve(cached);

  const pending = stillInFlight.get(key);
  if (pending) return pending;

  const task = (async (): Promise<string | null> => {
    const prewarm = getSharedStillRenderer();
    if (!prewarm) return null;
    const neon = options.neonColor ?? "pink";
    const pattern = options.patternKind ?? "mana_foil";
    const border = options.borderColor ?? "black";
    const cpuCacheKey = `${options.url}|${border}|${options.serialNumber ?? ""}`;
    // Keep the draw queue synchronous. Fetch maps and image during compilation.
    const [img, maps] = await Promise.all([
      loadImageCors(options.url),
      loadFinish(options.finish, pattern)?.catch(() => null) ?? null,
      prewarm.compilePromise,
    ]);
    if (!img || (!maps && options.finish !== "nonfoil")) {
      maps?.release();
      return null;
    }
    return new Promise<string | null>((resolve) => {
      const enqueueDraw = (): void => {
        sharedWebGLStudio.enqueueStill(() => {
          const ctx = getSharedStillRenderer();
          if (!ctx) {
            resolve(null);
            return;
          }
          if (!ctx.compiled) {
            void ctx.compilePromise.then(enqueueDraw);
            return;
          }
          let baked: BakedCardMaps | null = null;
          try {
            baked = buildCardTextures(
              img,
              ctx.renderer.capabilities.getMaxAnisotropy(),
              border,
              options.serialNumber,
              options.printSize ? undefined : cpuCacheKey,
            );
            bindCard(ctx.uniforms, baked, border, options.serialNumber);
            ctx.uniforms.uOriginalFrame.value = frameIndex(options.originalFrame);
            bindFinish(ctx.uniforms, maps, options.finish, neon, pattern);
            ctx.roundMesh.visible = !options.squareCorners;
            ctx.squareMesh.visible = Boolean(options.squareCorners);
            const vp = options.printSize
              ? sharedWebGLStudio.prepareViewport(1062, 1482)
              : sharedWebGLStudio.prepareViewport(STILL_W, STILL_H);
            if (!vp) {
              resolve(null);
              return;
            }
            vp.renderer.toneMappingExposure = 1.0;
            vp.renderer.render(ctx.scene, ctx.camera);

            const dataUrl = sharedWebGLStudio.captureRegionDataUrl(
              vp.pixelW,
              vp.pixelH,
              vp.srcY,
              "image/png",
            );
            if (!dataUrl) {
              resolve(null);
              return;
            }
            if (options.printSize) {
              resolve(dataUrl);
              return;
            }
            if (stillCache.size >= STILL_CACHE_MAX) {
              const oldestKey = stillCache.keys().next().value;
              if (oldestKey !== undefined) stillCache.delete(oldestKey);
            }
            stillCache.set(key, dataUrl);
            resolve(dataUrl);
          } catch {
            resolve(null);
          } finally {
            baked?.cardTex.dispose();
            baked?.maskTex.dispose();
            baked?.normalTex.dispose();
            ctx.uniforms.uCardTex.value = null;
            ctx.uniforms.uMaskTex.value = null;
            ctx.uniforms.uNormalTex.value = null;
            ctx.uniforms.uField.value = null;
            ctx.uniforms.uSpectrum.value = null;
            ctx.uniforms.uPatternTex.value = null;
          }
        });
      };
      enqueueDraw();
    }).finally(() => maps?.release());
  })().finally(() => {
    stillInFlight.delete(key);
  });

  stillInFlight.set(key, task);
  return task;
}
