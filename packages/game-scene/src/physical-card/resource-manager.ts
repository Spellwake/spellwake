import * as THREE from "three";
import { attachTableFoil, type TablePrint } from "@spellwake/booster-pack/table-foil";
import {
  CARD_HEIGHT,
  CARD_THICKNESS_SCALE,
  CARD_WIDTH,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
  createRimGeometry,
  createSoftSleeveGeometries,
  type CardGeometryDetail,
} from "spellwake-renderer-benchmark/card-geometry";
import type { LiveSceneDiagnosticsSnapshot } from "../card-diagnostics";

export interface SharedCardGeometrySet {
  readonly detail: CardGeometryDetail;
  readonly cardStock: THREE.ExtrudeGeometry;
  readonly frontFace: THREE.ShapeGeometry;
  readonly backFace: THREE.ShapeGeometry;
  readonly faceDownOverlay: THREE.ShapeGeometry;
  readonly sleeveBack: THREE.ShapeGeometry;
  readonly sleeveStock: THREE.ExtrudeGeometry;
  readonly sleeveSeam: THREE.BufferGeometry;
  readonly sleeveFrontFilm: THREE.ShapeGeometry;
  readonly rim: THREE.ShapeGeometry;
}

export interface ResidentSleeveSpec {
  readonly sleeveId: string | null;
  readonly sleeveFinish: "matte" | "smooth";
  readonly pigmentHex?: number | undefined;
  readonly bare?: boolean | undefined;
}

export interface ResidentSleeveMaterialSet {
  readonly key: string;
  readonly bare: boolean;
  readonly stock: THREE.MeshStandardMaterial;
  readonly sleeveSeam: THREE.MeshPhysicalMaterial;
  readonly sleeveStock: THREE.MeshStandardMaterial;
  readonly sleeveBack: THREE.MeshPhysicalMaterial;
  readonly sleeveFrontFilm: THREE.MeshPhysicalMaterial;
}

export type CardTextureLoaderFn = (
  url: string,
  signal: AbortSignal,
) => Promise<THREE.Texture | null>;

export type CardFoilBinderFn = (
  material: THREE.MeshStandardMaterial,
  texture: THREE.Texture,
  print: TablePrint,
  onReady: () => void,
) => () => void;

export interface PhysicalCardResourceManagerOptions {
  /** Maximum idle (0-lease) cached textures to retain in LRU order. Default 240. */
  maxIdleTextures?: number | undefined;
  /** Optional custom async texture loader (injectable for headless tests). */
  loadTexture?: CardTextureLoaderFn | undefined;
  /** Optional custom foil binder (defaults to `@spellwake/booster-pack/table-foil` `attachTableFoil`). */
  bindFoil?: CardFoilBinderFn | undefined;
  /** Callback notified whenever a material or texture finishes binding. */
  onInvalidate?: (() => void) | undefined;
}

export interface FaceSwapRequest {
  readonly faceKey: string;
  readonly url: string | null;
  readonly print?: TablePrint | null | undefined;
  readonly fallbackTextureKey?: string | null | undefined;
  readonly fallbackColorHex?: number | undefined;
}

export interface FaceSwapResult {
  readonly applied: boolean;
  readonly stale: boolean;
  readonly failed: boolean;
  readonly staleFaceCleared: boolean;
}

export interface ActorResourceBundle {
  readonly materialInstanceId: number;
  readonly geometryDetail: CardGeometryDetail;
  readonly hasCardWear: boolean;
  readonly geometries: SharedCardGeometrySet;
  sleeveKey: string;
  sleeveMaterials: ResidentSleeveMaterialSet;
  readonly faceMaterial: THREE.MeshStandardMaterial;
  readonly backFaceMaterial: THREE.MeshStandardMaterial;
  faceDownOverlayMaterial: THREE.MeshStandardMaterial | null;
  faceSourceKey: string;
  faceTextureKey: string | null;
  backFaceTextureKey: string | null;
  faceDownOverlayUrl: string | null;
  faceDownOverlayTextureKey: string | null;
  hasFoilLease: boolean;
  /** @internal */
  _releaseFoil: (() => void) | null;
  /** @internal */
  _faceRequestSeq: number;
  /** @internal */
  _faceAbort: AbortController | null;
  /** @internal */
  _backFaceRequestSeq: number;
  /** @internal */
  _backFaceAbort: AbortController | null;
  /** @internal */
  _overlayRequestSeq: number;
  /** @internal */
  _overlayAbort: AbortController | null;
  /** @internal */
  _disposed: boolean;
}

export interface ResourceManagerDiagnosticsSnapshot {
  ownedResources: LiveSceneDiagnosticsSnapshot["ownedResources"];
  activeLeases: {
    geometrySets: number;
    sleeveSets: number;
    textures: number;
    foil: number;
    faceDownOverlays: number;
  };
  counters: {
    geometriesCreated: number;
    geometriesDisposed: number;
    materialsCreated: number;
    materialsDisposed: number;
    texturesLoaded: number;
    texturesDisposed: number;
    textureLoadFailures: number;
    staleFacesPrevented: number;
    foilLeasesAcquired: number;
    foilLeasesReleased: number;
    faceDownOverlaysCreated: number;
    faceDownOverlaysDisposed: number;
    actorsAllocated: number;
    actorsDisposed: number;
    gpuReadbacks: number;
  };
}

const NEUTRAL_FACE_COLOR = 0xd8d0be;
const DEFAULT_SLEEVE_PIGMENT = 0x1e2433;
const DEFAULT_MAX_IDLE_TEXTURES = 240;

interface RefCountedGeometryEntry {
  set: SharedCardGeometrySet;
  refCount: number;
  geometries: readonly THREE.BufferGeometry[];
}

interface RefCountedSleeveEntry {
  set: ResidentSleeveMaterialSet;
  refCount: number;
  materials: readonly THREE.Material[];
}

interface CachedTextureEntry {
  key: string;
  texture: THREE.Texture;
  leaseCount: number;
  pinned?: boolean | undefined;
}

function defaultTextureLoader(
  url: string,
  signal: AbortSignal,
): Promise<THREE.Texture | null> {
  if (signal.aborted) return Promise.resolve(null);
  const loader = new THREE.TextureLoader();
  return loader
    .loadAsync(url)
    .then((texture) => {
      if (signal.aborted) {
        texture.dispose();
        return null;
      }
      texture.colorSpace = THREE.SRGBColorSpace;
      return texture;
    })
    .catch(() => null);
}

function sleeveSpecKey(spec: ResidentSleeveSpec): string {
  return [
    spec.bare ? "bare" : "sleeved",
    spec.sleeveId ?? "default",
    spec.sleeveFinish,
    spec.pigmentHex ?? DEFAULT_SLEEVE_PIGMENT,
  ].join("|");
}

/**
 * Deterministic resource ownership manager for the shared physical card runtime.
 *
 * Guarantees:
 * - Shared card geometries are created once per detail tier and reference-counted.
 * - Resident sleeve materials are shared across cards and piles with zero GPU readbacks.
 * - Textures are cached immutably with explicit lease tracking; active leases are never evicted.
 * - Failed face/printing swaps never leave a previous card's texture visible on the wrong card.
 * - Per-actor face-down overlay materials are deterministically disposed on clear or actor disposal.
 */
export class PhysicalCardResourceManager {
  private readonly maxIdleTextures: number;
  private readonly loadTextureFn: CardTextureLoaderFn;
  private readonly bindFoilFn: CardFoilBinderFn;
  private readonly onInvalidate: () => void;

  private readonly ownedGeometries = new Set<THREE.BufferGeometry>();
  private readonly ownedMaterials = new Set<THREE.Material>();
  private readonly ownedTextures = new Set<THREE.Texture>();

  private readonly geometryPool = new Map<CardGeometryDetail, RefCountedGeometryEntry>();
  private readonly sleevePool = new Map<string, RefCountedSleeveEntry>();
  private readonly textureCache = new Map<string, CachedTextureEntry>();
  private readonly pendingTextures = new Map<string, Promise<THREE.Texture | null>>();
  private readonly pendingTextureControllers = new Map<string, AbortController>();
  private readonly pendingTextureWaiters = new Map<string, number>();
  private readonly activeBundles = new Set<ActorResourceBundle>();

  private nextMaterialInstanceId = 0;
  private disposed = false;

  private counters = {
    geometriesCreated: 0,
    geometriesDisposed: 0,
    materialsCreated: 0,
    materialsDisposed: 0,
    texturesLoaded: 0,
    texturesDisposed: 0,
    textureLoadFailures: 0,
    staleFacesPrevented: 0,
    foilLeasesAcquired: 0,
    foilLeasesReleased: 0,
    faceDownOverlaysCreated: 0,
    faceDownOverlaysDisposed: 0,
    actorsAllocated: 0,
    actorsDisposed: 0,
    gpuReadbacks: 0,
  };

  constructor(options: PhysicalCardResourceManagerOptions = {}) {
    this.maxIdleTextures = Math.max(0, options.maxIdleTextures ?? DEFAULT_MAX_IDLE_TEXTURES);
    this.loadTextureFn = options.loadTexture ?? defaultTextureLoader;
    this.bindFoilFn =
      options.bindFoil ??
      ((material, texture, print, onReady) =>
        attachTableFoil(material, texture, print, onReady));
    this.onInvalidate = options.onInvalidate ?? (() => undefined);
  }

  get isDisposed(): boolean {
    return this.disposed;
  }

  private trackGeometry<T extends THREE.BufferGeometry>(geo: T): T {
    this.ownedGeometries.add(geo);
    this.counters.geometriesCreated += 1;
    return geo;
  }

  private releaseTrackedGeometry(geo: THREE.BufferGeometry): void {
    if (this.ownedGeometries.delete(geo)) {
      this.counters.geometriesDisposed += 1;
    }
    geo.dispose();
  }

  private trackMaterial<T extends THREE.Material>(mat: T): T {
    this.ownedMaterials.add(mat);
    this.counters.materialsCreated += 1;
    return mat;
  }

  private releaseTrackedMaterial(mat: THREE.Material): void {
    if (this.ownedMaterials.delete(mat)) {
      this.counters.materialsDisposed += 1;
    }
    mat.dispose();
  }

  private trackTexture<T extends THREE.Texture>(tex: T): T {
    this.ownedTextures.add(tex);
    this.counters.texturesLoaded += 1;
    return tex;
  }

  private releaseTrackedTexture(tex: THREE.Texture): void {
    if (this.ownedTextures.delete(tex)) {
      this.counters.texturesDisposed += 1;
    }
    tex.dispose();
  }

  /**
   * Acquire a reference-counted shared card geometry set for the given detail tier.
   */
  acquireGeometrySet(detail: CardGeometryDetail = "table"): SharedCardGeometrySet {
    this.assertNotDisposed();
    const existing = this.geometryPool.get(detail);
    if (existing) {
      existing.refCount += 1;
      return existing.set;
    }

    const shape = createCardSilhouette();
    const curveSegments = detail === "high" ? 14 : 8;
    const cardStock = this.trackGeometry(createCardStockGeometry(shape, detail));
    const frontFace = this.trackGeometry(
      createMappedFaceGeometry(shape, CARD_WIDTH, CARD_HEIGHT, curveSegments),
    );
    const backFace = this.trackGeometry(
      createMappedFaceGeometry(shape, CARD_WIDTH, CARD_HEIGHT, curveSegments),
    );
    backFace.rotateY(Math.PI);
    backFace.translate(0, 0, -0.0096 * CARD_THICKNESS_SCALE);

    const faceDownOverlay = this.trackGeometry(
      createMappedFaceGeometry(shape, CARD_WIDTH * 0.94, CARD_HEIGHT * 0.94, 6),
    );
    faceDownOverlay.rotateY(Math.PI);
    faceDownOverlay.translate(0, 0, -0.014 * CARD_THICKNESS_SCALE);

    const soft = createSoftSleeveGeometries(detail);
    const sleeveBack = this.trackGeometry(soft.backFace);
    const sleeveStock = this.trackGeometry(soft.stock);
    const sleeveSeam = this.trackGeometry(soft.seam);
    const sleeveFrontFilm = this.trackGeometry(soft.frontFilm);
    const rim = this.trackGeometry(createRimGeometry(0.14, detail === "high" ? 12 : 8));

    const set: SharedCardGeometrySet = {
      detail,
      cardStock,
      frontFace,
      backFace,
      faceDownOverlay,
      sleeveBack,
      sleeveStock,
      sleeveSeam,
      sleeveFrontFilm,
      rim,
    };

    const geometries: THREE.BufferGeometry[] = [
      cardStock,
      frontFace,
      backFace,
      faceDownOverlay,
      sleeveBack,
      sleeveStock,
      sleeveSeam,
      sleeveFrontFilm,
      rim,
    ];

    this.geometryPool.set(detail, { set, refCount: 1, geometries });
    return set;
  }

  releaseGeometrySet(detail: CardGeometryDetail): void {
    const entry = this.geometryPool.get(detail);
    if (!entry) return;
    entry.refCount -= 1;
    if (entry.refCount <= 0) {
      this.geometryPool.delete(detail);
      for (const geo of entry.geometries) {
        this.releaseTrackedGeometry(geo);
      }
    }
  }

  /**
   * Acquire a resident shared sleeve material set. Reused directly by cards
   * and expanded libraries with zero GPU readbacks.
   */
  acquireSleeveMaterialSet(spec: ResidentSleeveSpec): ResidentSleeveMaterialSet {
    this.assertNotDisposed();
    const key = sleeveSpecKey(spec);
    const existing = this.sleevePool.get(key);
    if (existing) {
      existing.refCount += 1;
      return existing.set;
    }

    const pigment = spec.pigmentHex ?? DEFAULT_SLEEVE_PIGMENT;
    const isMatte = spec.sleeveFinish === "matte";
    const stock = this.trackMaterial(
      new THREE.MeshStandardMaterial({
        color: 0x252328,
        roughness: 0.85,
        metalness: 0,
      }),
    );
    const sleeveStock = this.trackMaterial(
      new THREE.MeshStandardMaterial({
        color: pigment,
        roughness: isMatte ? 0.68 : 0.34,
        metalness: 0.04,
      }),
    );
    const sleeveSeam = this.trackMaterial(
      new THREE.MeshPhysicalMaterial({
        color: pigment,
        roughness: isMatte ? 0.64 : 0.3,
        metalness: 0.04,
        specularIntensity: 0.42,
      }),
    );
    const sleeveBack = this.trackMaterial(
      new THREE.MeshPhysicalMaterial({
        color: pigment,
        roughness: isMatte ? 0.63 : 0.28,
        metalness: 0.04,
        specularIntensity: 0.44,
        side: THREE.DoubleSide,
      }),
    );
    const sleeveFrontFilm = this.trackMaterial(
      new THREE.MeshPhysicalMaterial({
        color: 0xf4f8ff,
        transparent: true,
        opacity: 0.018,
        depthWrite: false,
        roughness: isMatte ? 0.32 : 0.16,
        clearcoat: isMatte ? 0.14 : 0.32,
        clearcoatRoughness: isMatte ? 0.32 : 0.14,
      }),
    );

    const set: ResidentSleeveMaterialSet = {
      key,
      bare: Boolean(spec.bare),
      stock,
      sleeveSeam,
      sleeveStock,
      sleeveBack,
      sleeveFrontFilm,
    };
    const materials: THREE.Material[] = [
      stock,
      sleeveStock,
      sleeveSeam,
      sleeveBack,
      sleeveFrontFilm,
    ];
    this.sleevePool.set(key, { set, refCount: 1, materials });
    return set;
  }

  releaseSleeveMaterialSet(key: string): void {
    const entry = this.sleevePool.get(key);
    if (!entry) return;
    entry.refCount -= 1;
    if (entry.refCount <= 0) {
      this.sleevePool.delete(key);
      for (const mat of entry.materials) {
        this.releaseTrackedMaterial(mat);
      }
    }
  }

  /**
   * Register a pre-built immutable texture (e.g., fallback or reconstructed card canvas)
   * into the cache under `key`.
   */
  registerTexture(
    key: string,
    texture: THREE.Texture,
    options?: { pin?: boolean | undefined },
  ): THREE.Texture {
    this.assertNotDisposed();
    const existing = this.textureCache.get(key);
    if (existing) {
      if (options?.pin) existing.pinned = true;
      if (existing.texture !== texture) {
        texture.dispose();
      }
      return existing.texture;
    }
    this.trackTexture(texture);
    this.textureCache.set(key, {
      key,
      texture,
      leaseCount: 0,
      pinned: options?.pin ?? false,
    });
    // Protect the newly registered texture from immediate eviction when maxIdleTextures === 0.
    this.evictIdleTextures(undefined, key);
    return texture;
  }

  /**
   * Acquire a leased texture by URL/key. Active leases and keys with in-flight
   * waiters are protected from LRU eviction.
   */
  async acquireTextureLease(
    key: string,
    signal?: AbortSignal | undefined,
  ): Promise<THREE.Texture | null> {
    if (this.disposed || signal?.aborted) return null;

    const cached = this.textureCache.get(key);
    if (cached) {
      // Touch for LRU ordering.
      this.textureCache.delete(key);
      this.textureCache.set(key, cached);
      cached.leaseCount += 1;
      return cached.texture;
    }

    const waitersBefore = this.pendingTextureWaiters.get(key) ?? 0;
    this.pendingTextureWaiters.set(key, waitersBefore + 1);

    let pending = this.pendingTextures.get(key);
    if (!pending) {
      const loadController = new AbortController();
      this.pendingTextureControllers.set(key, loadController);
      let loadPromise: Promise<THREE.Texture | null>;
      try {
        loadPromise = Promise.resolve(this.loadTextureFn(key, loadController.signal));
      } catch {
        loadPromise = Promise.resolve(null);
      }
      pending = loadPromise
        .then((loaded) => {
          if (!loaded) {
            if (!loadController.signal.aborted) {
              this.counters.textureLoadFailures += 1;
            }
            return null;
          }
          if (this.disposed || loadController.signal.aborted) {
            loaded.dispose();
            return null;
          }
          const already = this.textureCache.get(key);
          if (already) {
            if (already.texture !== loaded) loaded.dispose();
            return already.texture;
          }
          this.trackTexture(loaded);
          this.textureCache.set(key, { key, texture: loaded, leaseCount: 0 });
          return loaded;
        })
        .catch(() => {
          if (!loadController.signal.aborted) {
            this.counters.textureLoadFailures += 1;
          }
          return null;
        })
        .finally(() => {
          this.pendingTextures.delete(key);
          this.pendingTextureControllers.delete(key);
        });
      this.pendingTextures.set(key, pending);
    }

    try {
      const texture = await pending;
      if (!texture || this.disposed || signal?.aborted) {
        return null;
      }

      const entry = this.textureCache.get(key);
      if (!entry) return null;
      entry.leaseCount += 1;
      return entry.texture;
    } finally {
      const remaining = (this.pendingTextureWaiters.get(key) ?? 1) - 1;
      if (remaining <= 0) {
        this.pendingTextureWaiters.delete(key);
      } else {
        this.pendingTextureWaiters.set(key, remaining);
      }
      if (!this.disposed) {
        this.evictIdleTextures();
      }
    }
  }

  releaseTextureLease(key: string | null): void {
    if (!key) return;
    const entry = this.textureCache.get(key);
    if (!entry) return;
    entry.leaseCount = Math.max(0, entry.leaseCount - 1);
    this.evictIdleTextures();
  }

  /**
   * Evict idle (0-lease, unpinned, no pending waiters) textures when idle count exceeds `maxIdleTextures`.
   */
  evictIdleTextures(
    maxIdleOverride?: number | undefined,
    excludeKey?: string | undefined,
  ): number {
    const limit = maxIdleOverride ?? this.maxIdleTextures;
    let idleCount = 0;
    for (const entry of this.textureCache.values()) {
      if (
        entry.leaseCount === 0 &&
        !entry.pinned &&
        (this.pendingTextureWaiters.get(entry.key) ?? 0) === 0
      ) {
        idleCount += 1;
      }
    }
    let evicted = 0;
    for (const [key, entry] of this.textureCache.entries()) {
      if (idleCount <= limit) break;
      if (
        key === excludeKey ||
        entry.leaseCount > 0 ||
        entry.pinned ||
        (this.pendingTextureWaiters.get(key) ?? 0) > 0
      ) {
        continue;
      }
      this.textureCache.delete(key);
      this.releaseTrackedTexture(entry.texture);
      idleCount -= 1;
      evicted += 1;
    }
    return evicted;
  }

  /**
   * Allocate per-actor rendering resources using shared geometry and resident sleeve materials.
   */
  allocateActorResources(options: {
    detail?: CardGeometryDetail | undefined;
    sleeve?: ResidentSleeveSpec | undefined;
    hasCardWear?: boolean | undefined;
  } = {}): ActorResourceBundle {
    this.assertNotDisposed();
    const detail = options.detail ?? "table";
    const sleeveSpec: ResidentSleeveSpec = options.sleeve ?? {
      sleeveId: null,
      sleeveFinish: "matte",
    };

    const geometries = this.acquireGeometrySet(detail);
    const sleeveMaterials = this.acquireSleeveMaterialSet(sleeveSpec);
    const materialInstanceId = ++this.nextMaterialInstanceId;

    const faceMaterial: THREE.MeshStandardMaterial = this.trackMaterial(
      options.hasCardWear
        ? new THREE.MeshPhysicalMaterial({
            color: NEUTRAL_FACE_COLOR,
            roughness: 0.48,
            metalness: 0,
            specularIntensity: 0.24,
            clearcoat: 0.1,
            clearcoatRoughness: 0.34,
            envMapIntensity: 0.3,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          })
        : new THREE.MeshStandardMaterial({
            color: NEUTRAL_FACE_COLOR,
            roughness: 0.66,
            metalness: 0,
            envMapIntensity: 0.2,
            polygonOffset: true,
            polygonOffsetFactor: -2,
            polygonOffsetUnits: -2,
          }),
    );

    const backFaceMaterial = this.trackMaterial(
      new THREE.MeshStandardMaterial({
        color: NEUTRAL_FACE_COLOR,
        roughness: 0.72,
        metalness: 0,
        envMapIntensity: 0.16,
        polygonOffset: true,
        polygonOffsetFactor: -2,
        polygonOffsetUnits: -2,
      }),
    );

    const bundle: ActorResourceBundle = {
      materialInstanceId,
      geometryDetail: detail,
      hasCardWear: Boolean(options.hasCardWear),
      geometries,
      sleeveKey: sleeveMaterials.key,
      sleeveMaterials,
      faceMaterial,
      backFaceMaterial,
      faceDownOverlayMaterial: null,
      faceSourceKey: "",
      faceTextureKey: null,
      backFaceTextureKey: null,
      faceDownOverlayUrl: null,
      faceDownOverlayTextureKey: null,
      hasFoilLease: false,
      _releaseFoil: null,
      _faceRequestSeq: 0,
      _faceAbort: null,
      _backFaceRequestSeq: 0,
      _backFaceAbort: null,
      _overlayRequestSeq: 0,
      _overlayAbort: null,
      _disposed: false,
    };

    this.activeBundles.add(bundle);
    this.counters.actorsAllocated += 1;
    return bundle;
  }

  /**
   * Swap an actor's resident sleeve material set cleanly without recreating the actor.
   */
  updateActorSleeve(
    bundle: ActorResourceBundle,
    spec: ResidentSleeveSpec,
  ): ResidentSleeveMaterialSet {
    this.assertNotDisposed();
    if (bundle._disposed) return bundle.sleeveMaterials;
    const nextKey = sleeveSpecKey(spec);
    if (bundle.sleeveKey === nextKey) return bundle.sleeveMaterials;
    const nextSet = this.acquireSleeveMaterialSet(spec);
    const prevKey = bundle.sleeveKey;
    bundle.sleeveKey = nextSet.key;
    bundle.sleeveMaterials = nextSet;
    this.releaseSleeveMaterialSet(prevKey);
    return nextSet;
  }

  private releaseBundleFoil(bundle: ActorResourceBundle): void {
    if (bundle._releaseFoil) {
      const release = bundle._releaseFoil;
      bundle._releaseFoil = null;
      bundle.hasFoilLease = false;
      this.counters.foilLeasesReleased += 1;
      release();
    }
  }

  /**
   * Swap an actor's front face artwork and optional foil finish with zero stale-face leaks.
   *
   * If a printing/face swap fails to load, the previous card's texture and foil are
   * guaranteed to be detached and cleared (or replaced with the specified fallback),
   * never leaving another card's artwork visible on this actor.
   */
  async swapActorFace(
    bundle: ActorResourceBundle,
    request: FaceSwapRequest,
  ): Promise<FaceSwapResult> {
    if (this.disposed || bundle._disposed) {
      return { applied: false, stale: true, failed: false, staleFaceCleared: false };
    }

    const desiredKey = request.url ?? request.fallbackTextureKey ?? null;
    if (
      !bundle._faceAbort &&
      bundle.faceSourceKey === request.faceKey &&
      bundle.faceTextureKey === desiredKey
    ) {
      return { applied: desiredKey !== null, stale: false, failed: false, staleFaceCleared: false };
    }

    const requestSeq = ++bundle._faceRequestSeq;
    bundle._faceAbort?.abort();
    const abortController = new AbortController();
    bundle._faceAbort = abortController;

    // Immediately detach old foil & stale face map whenever face identity changes
    // or the face is being cleared (`url === null`) so a slow or failed swap
    // NEVER shows the previous card's baked texture or leaks a lease.
    let staleFaceCleared = false;
    const hadPreviousFace =
      bundle.faceMaterial.map !== null || bundle.hasFoilLease || bundle.faceTextureKey !== null;
    if (hadPreviousFace && (bundle.faceSourceKey !== request.faceKey || request.url === null)) {
      this.releaseBundleFoil(bundle);
      this.releaseTextureLease(bundle.faceTextureKey);
      bundle.faceTextureKey = null;
      bundle.faceMaterial.map = null;
      bundle.faceMaterial.color.setHex(request.fallbackColorHex ?? NEUTRAL_FACE_COLOR);
      bundle.faceMaterial.needsUpdate = true;
      staleFaceCleared = true;
      this.counters.staleFacesPrevented += 1;
    }

    bundle.faceSourceKey = request.faceKey;

    if (!request.url) {
      const appliedFallback = await this.applyFallbackTextureIfPresent(
        bundle,
        request.fallbackTextureKey,
        requestSeq,
        abortController.signal,
      );
      if (bundle._faceAbort === abortController) {
        bundle._faceAbort = null;
      }
      this.onInvalidate();
      return {
        applied: appliedFallback,
        stale: false,
        failed: false,
        staleFaceCleared,
      };
    }

    const loaded = await this.acquireTextureLease(request.url, abortController.signal);
    if (bundle._faceAbort === abortController) {
      bundle._faceAbort = null;
    }
    if (
      this.disposed ||
      bundle._disposed ||
      bundle._faceRequestSeq !== requestSeq ||
      abortController.signal.aborted
    ) {
      if (loaded) {
        this.releaseTextureLease(request.url);
      }
      return { applied: false, stale: true, failed: false, staleFaceCleared };
    }

    if (!loaded) {
      // Load failed: ensure no previous texture remains and apply fallback if supplied.
      this.releaseBundleFoil(bundle);
      this.releaseTextureLease(bundle.faceTextureKey);
      bundle.faceTextureKey = null;
      bundle.faceMaterial.map = null;
      bundle.faceMaterial.color.setHex(request.fallbackColorHex ?? NEUTRAL_FACE_COLOR);
      bundle.faceMaterial.needsUpdate = true;
      if (!staleFaceCleared && hadPreviousFace) {
        staleFaceCleared = true;
        this.counters.staleFacesPrevented += 1;
      }
      await this.applyFallbackTextureIfPresent(
        bundle,
        request.fallbackTextureKey,
        requestSeq,
        abortController.signal,
      );
      this.onInvalidate();
      return {
        applied: false,
        stale: false,
        failed: true,
        staleFaceCleared,
      };
    }

    // Bind new texture cleanly.
    const previousKey = bundle.faceTextureKey;
    bundle.faceTextureKey = request.url;
    if (previousKey && previousKey !== request.url) {
      this.releaseTextureLease(previousKey);
    }
    this.releaseBundleFoil(bundle);

    bundle.faceMaterial.map = loaded;
    bundle.faceMaterial.color.setHex(0xffffff);
    bundle.faceMaterial.needsUpdate = true;

    if (request.print && request.print.finish !== "nonfoil") {
      bundle._releaseFoil = this.bindFoilFn(
        bundle.faceMaterial,
        loaded,
        request.print,
        this.onInvalidate,
      );
      bundle.hasFoilLease = true;
      this.counters.foilLeasesAcquired += 1;
    }

    this.onInvalidate();
    return {
      applied: true,
      stale: false,
      failed: false,
      staleFaceCleared,
    };
  }

  private async applyFallbackTextureIfPresent(
    bundle: ActorResourceBundle,
    fallbackKey: string | null | undefined,
    requestSeq: number,
    signal: AbortSignal,
  ): Promise<boolean> {
    if (!fallbackKey) return false;
    const fallbackTex = await this.acquireTextureLease(fallbackKey, signal);
    if (
      !fallbackTex ||
      this.disposed ||
      bundle._disposed ||
      bundle._faceRequestSeq !== requestSeq ||
      signal.aborted
    ) {
      if (fallbackTex) this.releaseTextureLease(fallbackKey);
      return false;
    }
    bundle.faceTextureKey = fallbackKey;
    bundle.faceMaterial.map = fallbackTex;
    bundle.faceMaterial.color.setHex(0xffffff);
    bundle.faceMaterial.needsUpdate = true;
    return true;
  }

  /**
   * Swap an actor's reverse-face artwork (for double-faced physical 180-degree flips)
   * with the same zero-stale-face guarantee as front face swaps.
   */
  async swapActorBackFace(
    bundle: ActorResourceBundle,
    url: string | null,
  ): Promise<boolean> {
    if (this.disposed || bundle._disposed) return false;
    if (!bundle._backFaceAbort && bundle.backFaceTextureKey === url) {
      return url !== null;
    }

    const requestSeq = ++bundle._backFaceRequestSeq;
    bundle._backFaceAbort?.abort();
    const abortController = new AbortController();
    bundle._backFaceAbort = abortController;

    if (bundle.backFaceTextureKey !== null || bundle.backFaceMaterial.map !== null) {
      this.releaseTextureLease(bundle.backFaceTextureKey);
      bundle.backFaceTextureKey = null;
      bundle.backFaceMaterial.map = null;
      bundle.backFaceMaterial.color.setHex(NEUTRAL_FACE_COLOR);
      bundle.backFaceMaterial.needsUpdate = true;
      this.counters.staleFacesPrevented += 1;
    }

    if (!url) {
      if (bundle._backFaceAbort === abortController) {
        bundle._backFaceAbort = null;
      }
      this.onInvalidate();
      return false;
    }

    const loaded = await this.acquireTextureLease(url, abortController.signal);
    if (bundle._backFaceAbort === abortController) {
      bundle._backFaceAbort = null;
    }
    if (
      this.disposed ||
      bundle._disposed ||
      bundle._backFaceRequestSeq !== requestSeq ||
      abortController.signal.aborted
    ) {
      if (loaded) this.releaseTextureLease(url);
      return false;
    }
    if (!loaded) {
      this.onInvalidate();
      return false;
    }

    bundle.backFaceTextureKey = url;
    bundle.backFaceMaterial.map = loaded;
    bundle.backFaceMaterial.color.setHex(0xffffff);
    bundle.backFaceMaterial.needsUpdate = true;
    this.onInvalidate();
    return true;
  }

  /**
   * Bind or clear a per-actor face-down reminder overlay material (e.g. Morph/Manifest/Disguise).
   * Deterministically disposes the overlay material and releases its texture lease whenever
   * cleared or when the actor is pooled/disposed (zero material leak).
   */
  async setActorFaceDownOverlay(
    bundle: ActorResourceBundle,
    overlayUrl: string | null,
  ): Promise<THREE.MeshStandardMaterial | null> {
    if (this.disposed || bundle._disposed) return null;

    if (!overlayUrl) {
      this.clearActorFaceDownOverlay(bundle);
      return null;
    }

    if (
      bundle.faceDownOverlayUrl === overlayUrl &&
      bundle.faceDownOverlayMaterial &&
      bundle.faceDownOverlayTextureKey === overlayUrl
    ) {
      return bundle.faceDownOverlayMaterial;
    }

    const reqSeq = ++bundle._overlayRequestSeq;
    bundle._overlayAbort?.abort();
    const abortController = new AbortController();
    bundle._overlayAbort = abortController;
    bundle.faceDownOverlayUrl = overlayUrl;

    if (!bundle.faceDownOverlayMaterial) {
      bundle.faceDownOverlayMaterial = this.trackMaterial(
        new THREE.MeshStandardMaterial({
          color: 0xffffff,
          transparent: true,
          opacity: 0.64,
          depthWrite: false,
          roughness: 0.62,
          metalness: 0,
          envMapIntensity: 0.16,
          polygonOffset: true,
          polygonOffsetFactor: -3,
          polygonOffsetUnits: -3,
        }),
      );
      this.counters.faceDownOverlaysCreated += 1;
    } else {
      // Clear stale overlay map while new overlay loads.
      this.releaseTextureLease(bundle.faceDownOverlayTextureKey);
      bundle.faceDownOverlayTextureKey = null;
      bundle.faceDownOverlayMaterial.map = null;
      bundle.faceDownOverlayMaterial.needsUpdate = true;
    }

    const tex = await this.acquireTextureLease(overlayUrl, abortController.signal);
    if (
      this.disposed ||
      bundle._disposed ||
      bundle._overlayRequestSeq !== reqSeq ||
      abortController.signal.aborted
    ) {
      if (tex) this.releaseTextureLease(overlayUrl);
      return null;
    }

    if (!tex || !bundle.faceDownOverlayMaterial) {
      this.clearActorFaceDownOverlay(bundle);
      return null;
    }

    bundle.faceDownOverlayTextureKey = overlayUrl;
    bundle.faceDownOverlayMaterial.map = tex;
    bundle.faceDownOverlayMaterial.needsUpdate = true;
    this.onInvalidate();
    return bundle.faceDownOverlayMaterial;
  }

  clearActorFaceDownOverlay(bundle: ActorResourceBundle): void {
    bundle._overlayRequestSeq += 1;
    bundle._overlayAbort?.abort();
    bundle._overlayAbort = null;
    bundle.faceDownOverlayUrl = null;
    if (bundle.faceDownOverlayTextureKey) {
      this.releaseTextureLease(bundle.faceDownOverlayTextureKey);
      bundle.faceDownOverlayTextureKey = null;
    }
    if (bundle.faceDownOverlayMaterial) {
      const mat = bundle.faceDownOverlayMaterial;
      bundle.faceDownOverlayMaterial = null;
      mat.map = null;
      this.releaseTrackedMaterial(mat);
      this.counters.faceDownOverlaysDisposed += 1;
    }
  }

  /**
   * Release dynamic face, foil, and overlay leases when an actor enters the
   * offscreen pool so pooled shells hold zero stale face textures or overlay materials.
   */
  resetActorForPool(bundle: ActorResourceBundle): void {
    if (bundle._disposed) return;
    bundle._faceRequestSeq += 1;
    bundle._faceAbort?.abort();
    bundle._faceAbort = null;
    bundle._backFaceRequestSeq += 1;
    bundle._backFaceAbort?.abort();
    bundle._backFaceAbort = null;

    this.releaseBundleFoil(bundle);
    this.releaseTextureLease(bundle.faceTextureKey);
    bundle.faceTextureKey = null;
    this.releaseTextureLease(bundle.backFaceTextureKey);
    bundle.backFaceTextureKey = null;
    bundle.faceSourceKey = "";
    bundle.faceMaterial.map = null;
    bundle.faceMaterial.color.setHex(NEUTRAL_FACE_COLOR);
    bundle.faceMaterial.needsUpdate = true;
    bundle.backFaceMaterial.map = null;
    bundle.backFaceMaterial.color.setHex(NEUTRAL_FACE_COLOR);
    bundle.backFaceMaterial.needsUpdate = true;

    this.clearActorFaceDownOverlay(bundle);
  }

  /**
   * Deterministically dispose all per-actor materials and decrement all shared
   * geometry, sleeve, texture, and foil leases.
   */
  disposeActorResources(bundle: ActorResourceBundle): void {
    if (bundle._disposed) return;
    bundle._disposed = true;
    this.activeBundles.delete(bundle);

    bundle._faceRequestSeq += 1;
    bundle._faceAbort?.abort();
    bundle._faceAbort = null;
    bundle._backFaceRequestSeq += 1;
    bundle._backFaceAbort?.abort();
    bundle._backFaceAbort = null;

    this.releaseBundleFoil(bundle);
    this.clearActorFaceDownOverlay(bundle);

    this.releaseTextureLease(bundle.faceTextureKey);
    bundle.faceTextureKey = null;
    this.releaseTextureLease(bundle.backFaceTextureKey);
    bundle.backFaceTextureKey = null;

    bundle.faceMaterial.map = null;
    this.releaseTrackedMaterial(bundle.faceMaterial);
    bundle.backFaceMaterial.map = null;
    this.releaseTrackedMaterial(bundle.backFaceMaterial);

    this.releaseSleeveMaterialSet(bundle.sleeveKey);
    this.releaseGeometrySet(bundle.geometryDetail);
    this.counters.actorsDisposed += 1;
  }

  getDiagnosticsSnapshot(): ResourceManagerDiagnosticsSnapshot {
    let activeTextureLeases = 0;
    for (const entry of this.textureCache.values()) {
      activeTextureLeases += entry.leaseCount;
    }
    let activeFoilLeases = 0;
    let activeOverlays = 0;
    for (const bundle of this.activeBundles) {
      if (bundle.hasFoilLease) activeFoilLeases += 1;
      if (bundle.faceDownOverlayMaterial) activeOverlays += 1;
    }

    return {
      ownedResources: {
        geometries: this.ownedGeometries.size,
        materials: this.ownedMaterials.size,
        textures: this.ownedTextures.size,
      },
      activeLeases: {
        geometrySets: this.geometryPool.size,
        sleeveSets: this.sleevePool.size,
        textures: activeTextureLeases,
        foil: activeFoilLeases,
        faceDownOverlays: activeOverlays,
      },
      counters: { ...this.counters },
    };
  }

  /**
   * Dispose every active actor bundle, shared geometry, sleeve material, and cached texture.
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;

    for (const controller of this.pendingTextureControllers.values()) {
      controller.abort();
    }
    this.pendingTextureControllers.clear();
    this.pendingTextureWaiters.clear();

    for (const bundle of Array.from(this.activeBundles)) {
      this.disposeActorResources(bundle);
    }

    for (const [, entry] of this.geometryPool) {
      for (const geo of entry.geometries) {
        this.releaseTrackedGeometry(geo);
      }
    }
    this.geometryPool.clear();

    for (const [, entry] of this.sleevePool) {
      for (const mat of entry.materials) {
        this.releaseTrackedMaterial(mat);
      }
    }
    this.sleevePool.clear();

    for (const [, entry] of this.textureCache) {
      this.releaseTrackedTexture(entry.texture);
    }
    this.textureCache.clear();
    this.pendingTextures.clear();

    // Defensive sweep in case any tracked resource remained.
    for (const geo of Array.from(this.ownedGeometries)) {
      this.releaseTrackedGeometry(geo);
    }
    for (const mat of Array.from(this.ownedMaterials)) {
      this.releaseTrackedMaterial(mat);
    }
    for (const tex of Array.from(this.ownedTextures)) {
      this.releaseTrackedTexture(tex);
    }
  }

  private assertNotDisposed(): void {
    if (this.disposed) {
      throw new Error("PhysicalCardResourceManager has already been disposed");
    }
  }
}

export const DEFAULT_CARD_PHYSICAL_DIMENSIONS = {
  width: SLEEVE_WIDTH,
  height: SLEEVE_HEIGHT,
  thickness: 0.026 * CARD_THICKNESS_SCALE,
} as const;
