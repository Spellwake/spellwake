import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";

/** Crop rectangle matching `PortraitCrop` in the Play app (`0..1` center + zoom `>= 1`). */
export interface LiveSealPortraitCrop {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
}

/** Per-seat 3D portrait seal state passed from the match table into the live 3D scene. */
export interface LiveSceneSeatSeal {
  readonly seatId: string;
  readonly sealId: string;
  readonly portraitUrl?: string | null | undefined;
  readonly portraitCrop?: LiveSealPortraitCrop | null | undefined;
  readonly isViewer: boolean;
  readonly targetable?: boolean | undefined;
  readonly targeted?: boolean | undefined;
}

/** Optional live gemstone overlay attachment supplied by `@spellwake/rank-emblem`. */
export interface LiveSealGemAttachment {
  readonly group: unknown;
  update(t: number): void;
  dispose(): void;
}

export interface SeatPlaymatWorldPose {
  readonly seatId: string;
  readonly cx: number;
  readonly cz: number;
  readonly mw: number;
  readonly mh: number;
  readonly isViewer: boolean;
}

/** Seal on the rear lip, companion just inside the player’s upper right corner. */
export function seatLanes(mat: SeatPlaymatWorldPose, pitch = 0) {
  const direction = mat.cz < 0 ? -1 : 1;
  return {
    sealX: mat.cx,
    z: mat.cz + direction * mat.mh * 0.58,
    petX: mat.cx + direction * mat.mw * 0.424,
    // Both silhouettes rise toward the far rail in projection. Move the
    // footing toward the viewer as the sightline gets shallower.
    petZ: mat.cz - direction * mat.mh * 0.338 + Math.min(1.13, 1.02 * Math.tan(pitch)),
  };
}

export interface SeatSealWorldAnchor {
  readonly x: number;
  readonly y: number;
  readonly z: number;
  readonly radiusWorld: number;
  readonly isViewer: boolean;
}

const gltfLoader = new GLTFLoader();
const MAX_SEAL_TEMPLATE_CACHE = 16;
const MAX_PORTRAIT_SOURCE_CACHE = 32;
const sealTemplateCache = new Map<string, Promise<THREE.Group>>();
const portraitSourceCache = new Map<string, Promise<CanvasImageSource | null>>();

function loadSealTemplate(glbBaseUrl: string, sealId: string): Promise<THREE.Group> {
  const url = `${glbBaseUrl.replace(/\/+$/, "")}/${sealId}.glb`;
  const cached = sealTemplateCache.get(url);
  if (cached) {
    // Refresh LRU order.
    sealTemplateCache.delete(url);
    sealTemplateCache.set(url, cached);
    return cached;
  }
  const pending = gltfLoader.loadAsync(url).then((gltf) => {
    gltf.scene.traverse((obj) => {
      if ((obj as THREE.Mesh).isMesh) {
        const mesh = obj as THREE.Mesh;
        const mats = Array.isArray(mesh.material) ? mesh.material : [mesh.material];
        for (const mat of mats) {
          if (mat && "envMapIntensity" in mat) {
            (mat as THREE.MeshStandardMaterial).envMapIntensity = 1.55;
          }
        }
      }
    });
    return gltf.scene;
  });
  if (sealTemplateCache.size >= MAX_SEAL_TEMPLATE_CACHE) {
    const oldestKey = sealTemplateCache.keys().next().value;
    if (oldestKey !== undefined) sealTemplateCache.delete(oldestKey);
  }
  sealTemplateCache.set(url, pending);
  pending.catch(() => {
    sealTemplateCache.delete(url);
  });
  return pending;
}

function loadImageViaElement(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * Fetches portrait artwork with explicit CORS mode so Chromium's non-CORS `<img>`
 * cache cannot taint WebGL textures, caching decoded sources across tabletop seats.
 */
function loadPortraitImageSource(url: string): Promise<CanvasImageSource | null> {
  const cached = portraitSourceCache.get(url);
  if (cached) {
    portraitSourceCache.delete(url);
    portraitSourceCache.set(url, cached);
    return cached;
  }

  const promise = (async (): Promise<CanvasImageSource | null> => {
    try {
      const response = await fetch(url, { mode: "cors", credentials: "omit" });
      if (response.ok) {
        const blob = await response.blob();
        if (typeof createImageBitmap === "function") {
          return await createImageBitmap(blob);
        }
        const objectUrl = URL.createObjectURL(blob);
        try {
          const img = await loadImageViaElement(objectUrl);
          if (img) return img;
        } finally {
          URL.revokeObjectURL(objectUrl);
        }
      }
    } catch {
      // Fall back to direct CORS Image load below.
    }
    return loadImageViaElement(url);
  })();

  if (portraitSourceCache.size >= MAX_PORTRAIT_SOURCE_CACHE) {
    const oldestKey = portraitSourceCache.keys().next().value;
    if (oldestKey !== undefined) {
      const evicted = portraitSourceCache.get(oldestKey);
      portraitSourceCache.delete(oldestKey);
      void evicted?.then((src) => {
        if (src && typeof ImageBitmap !== "undefined" && src instanceof ImageBitmap) {
          src.close();
        }
      });
    }
  }
  portraitSourceCache.set(url, promise);
  void promise.then((source) => {
    if (source === null) {
      portraitSourceCache.delete(url);
    }
  });
  return promise;
}

function imageDimensions(source: CanvasImageSource): { width: number; height: number } {
  if ("naturalWidth" in source && typeof source.naturalWidth === "number") {
    return {
      width: Math.max(1, source.naturalWidth),
      height: Math.max(1, source.naturalHeight),
    };
  }
  if (
    "width" in source &&
    typeof source.width === "number" &&
    "height" in source &&
    typeof source.height === "number"
  ) {
    return {
      width: Math.max(1, source.width),
      height: Math.max(1, source.height),
    };
  }
  return { width: 512, height: 512 };
}

async function loadCroppedPortraitTexture(
  url: string,
  crop: LiveSealPortraitCrop | null | undefined,
): Promise<THREE.CanvasTexture | null> {
  const source = await loadPortraitImageSource(url);
  if (!source) return null;

  const size = 512;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;

  ctx.fillStyle = "#161b26";
  ctx.fillRect(0, 0, size, size);

  const { width: iw, height: ih } = imageDimensions(source);
  const zoom = Math.max(1, crop?.scale ?? 1);
  const cx = crop?.x ?? 0.5;
  const cy = crop?.y ?? 0.5;
  const baseScale = Math.max(size / iw, size / ih) * zoom;
  const drawW = iw * baseScale;
  const drawH = ih * baseScale;
  const dx = size * 0.5 - cx * drawW;
  const dy = size * 0.5 - cy * drawH;
  const clampedX = Math.min(0, Math.max(size - drawW, dx));
  const clampedY = Math.min(0, Math.max(size - drawH, dy));

  ctx.drawImage(source, clampedX, clampedY, drawW, drawH);

  const vig = ctx.createRadialGradient(
    size * 0.5,
    size * 0.5,
    size * 0.36,
    size * 0.5,
    size * 0.5,
    size * 0.52,
  );
  vig.addColorStop(0, "rgba(0,0,0,0)");
  vig.addColorStop(1, "rgba(4,7,14,0.3)");
  ctx.fillStyle = vig;
  ctx.fillRect(0, 0, size, size);

  const tex = new THREE.CanvasTexture(canvas);
  tex.flipY = false;
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 4;
  tex.needsUpdate = true;
  return tex;
}

/**
 * Compute safe vertical Y center for a flat-angled 3D seal so no rim vertex
 * ever clips into the walnut tabletop (zero floor glitching, no bulky pedestal).
 */
function safeSealCenterY(scale: number, tiltFromFlatRad: number): number {
  const outerRadius = 1.04 * scale;
  const halfDepth = 0.14 * scale;
  return outerRadius * Math.sin(Math.abs(tiltFromFlatRad)) + halfDepth + 0.06;
}

export const SEAT_SEAL_HOVER_YAW_RAD = 0.22;
export const SEAT_SEAL_HOVER_PITCH_RAD = 0.16;

interface MountedSeatSeal {
  readonly seatId: string;
  signature: string;
  readonly root: THREE.Group;
  readonly sealHolder: THREE.Group;
  readonly frame: { material: THREE.MeshStandardMaterial; base: THREE.Color; intensity: number }[];
  gemAttachment: LiveSealGemAttachment | null;
  portraitTex: THREE.CanvasTexture | null;
  ownedMats: THREE.Material[];
  targetable: boolean;
  targeted: boolean;
  isViewer: boolean;
  scale: number;
  loadToken: number;
  hoverTargetX: number;
  hoverTargetY: number;
  hoverTargetLift: number;
  hoverRotX: number;
  hoverRotY: number;
  hoverLift: number;
}

/**
 * Physical 3D portrait seals rest at each player's seat behind the mat.
 */
export class SeatSeals3DRig {
  readonly group = new THREE.Group();
  private readonly glbBaseUrl: string;
  private readonly buildGems:
    | ((sealId: string) => LiveSealGemAttachment | null)
    | undefined;
  private readonly onDirty: () => void;
  private readonly mounted = new Map<string, MountedSeatSeal>();
  private disposed = false;

  constructor(options: {
    glbBaseUrl: string;
    buildGems?: ((sealId: string) => LiveSealGemAttachment | null) | undefined;
    onDirty: () => void;
  }) {
    this.group.name = "spellwake-seat-seals-3d";
    this.glbBaseUrl = options.glbBaseUrl;
    this.buildGems = options.buildGems;
    this.onDirty = options.onDirty;
  }

  private disposeEntryVisuals(entry: MountedSeatSeal): void {
    entry.gemAttachment?.dispose();
    entry.gemAttachment = null;
    entry.portraitTex?.dispose();
    entry.portraitTex = null;
    for (const mat of entry.ownedMats) mat.dispose();
    entry.ownedMats = [];
    entry.frame.length = 0;
    while (entry.sealHolder.children.length > 0) {
      entry.sealHolder.remove(entry.sealHolder.children[0]!);
    }
  }

  private removeEntry(seatId: string): void {
    const entry = this.mounted.get(seatId);
    if (!entry) return;
    entry.loadToken += 1;
    this.disposeEntryVisuals(entry);
    entry.root.removeFromParent();
    this.mounted.delete(seatId);
  }

  sync(
    playmats: readonly SeatPlaymatWorldPose[],
    seals: readonly LiveSceneSeatSeal[],
    isOverview: boolean,
  ): void {
    if (this.disposed) return;
    const sealBySeat = new Map(seals.map((s) => [s.seatId, s] as const));
    const activeSeatIds = new Set<string>();

    for (const mat of playmats) {
      const spec = sealBySeat.get(mat.seatId);
      if (!spec) continue;
      activeSeatIds.add(mat.seatId);

      let entry = this.mounted.get(mat.seatId);
      if (!entry) {
        const root = new THREE.Group();
        const sealHolder = new THREE.Group();
        root.add(sealHolder);
        this.group.add(root);

        entry = {
          seatId: mat.seatId,
          signature: "",
          root,
          sealHolder,
          frame: [],
          gemAttachment: null,
          portraitTex: null,
          ownedMats: [],
          targetable: false,
          targeted: false,
          isViewer: mat.isViewer,
          scale: 1.5,
          loadToken: 0,
          hoverTargetX: 0,
          hoverTargetY: 0,
          hoverTargetLift: 0,
          hoverRotX: 0,
          hoverRotY: 0,
          hoverLift: 0,
        };
        this.mounted.set(mat.seatId, entry);
      }

      // Proportional, restrained 3D seal scale (never bloated)
      const scale = THREE.MathUtils.clamp(mat.mh * 0.128, 1.15, 1.55);
      const tiltRad = isOverview ? 0.06 : 0.14;
      // Clear the fabric and its bevel where the seal meets the mat.
      const sealY = safeSealCenterY(scale, tiltRad) + 0.08;

      const { sealX: posX, z: posZ } = seatLanes(mat);

      entry.root.position.set(posX, sealY, posZ);
      entry.root.rotation.set(-Math.PI / 2 + tiltRad, 0, 0);
      entry.sealHolder.scale.setScalar(scale);

      entry.targetable = Boolean(spec.targetable);
      entry.targeted = Boolean(spec.targeted);
      entry.isViewer = mat.isViewer;
      entry.scale = scale;

      const sig = `${spec.sealId}|${spec.portraitUrl ?? ""}|${spec.portraitCrop?.x ?? 0.5}|${spec.portraitCrop?.y ?? 0.5}|${spec.portraitCrop?.scale ?? 1}`;
      if (sig !== entry.signature) {
        entry.signature = sig;
        entry.loadToken += 1;
        const myToken = entry.loadToken;
        this.disposeEntryVisuals(entry);

        const targetEntry = entry;
        void Promise.all([
          loadSealTemplate(this.glbBaseUrl, spec.sealId),
          spec.portraitUrl
            ? loadCroppedPortraitTexture(spec.portraitUrl, spec.portraitCrop)
            : Promise.resolve(null),
        ])
          .then(([template, avatarTex]) => {
            if (this.disposed || targetEntry.loadToken !== myToken) {
              avatarTex?.dispose();
              return;
            }
            targetEntry.portraitTex = avatarTex;
            const cloned = template.clone(true);
            cloned.traverse((obj) => {
              if ((obj as THREE.Mesh).isMesh) {
                const mesh = obj as THREE.Mesh;
                mesh.castShadow = true;
                mesh.receiveShadow = true;
                if (mesh.name === "PortraitAperture") {
                  // Match the profile's aperture. Only the frame and gems take room lighting.
                  mesh.receiveShadow = false;
                  const pMat = new THREE.MeshBasicMaterial({
                    color: avatarTex ? 0xffffff : 0x1b212d,
                    map: avatarTex ?? null,
                    toneMapped: false,
                    side: THREE.DoubleSide,
                  });
                  mesh.material = pMat;
                  targetEntry.ownedMats.push(pMat);
                } else {
                  // Frame highlights belong to this seat, never the cached GLB
                  // or the portrait. Follow the actual silhouette at any angle.
                  const own = (source: THREE.Material) => {
                    if (!(source instanceof THREE.MeshStandardMaterial)) return source;
                    const material = source.clone();
                    targetEntry.ownedMats.push(material);
                    targetEntry.frame.push({
                      material,
                      base: material.emissive.clone(),
                      intensity: material.emissiveIntensity,
                    });
                    return material;
                  };
                  mesh.material = Array.isArray(mesh.material)
                    ? mesh.material.map(own)
                    : own(mesh.material);
                }
              }
            });
            const gems = cloned.userData.integratedGems === true
              ? null
              : this.buildGems?.(spec.sealId) ?? null;
            if (gems && gems.group instanceof THREE.Object3D) {
              cloned.add(gems.group);
              targetEntry.gemAttachment = gems;
            }
            targetEntry.sealHolder.add(cloned);
            this.onDirty();
          })
          .catch(() => {
            // Keep clean fallback state if a seal GLB fails to fetch in offline/test contexts.
          });
      }
    }

    for (const seatId of [...this.mounted.keys()]) {
      if (!activeSeatIds.has(seatId)) {
        this.removeEntry(seatId);
      }
    }
  }

  /**
   * Sets a subtle cursor-follow 3D hover shift for a tabletop seat badge
   * (matching the card / Play modal hover shift). Returns true when targets
   * changed so the scene can schedule a frame without idle rendering.
   */
  setHoverTilt(
    seatId: string,
    tilt: { readonly x: number; readonly y: number } | null,
  ): boolean {
    if (this.disposed) return false;
    const entry = this.mounted.get(seatId);
    if (!entry) return false;
    const nextY = tilt
      ? THREE.MathUtils.clamp(tilt.x, -1, 1) * SEAT_SEAL_HOVER_YAW_RAD
      : 0;
    const nextX = tilt
      ? THREE.MathUtils.clamp(tilt.y, -1, 1) * SEAT_SEAL_HOVER_PITCH_RAD
      : 0;
    // Lift slightly along local +Z (surface normal) while tilted so the lower
    // bezel never clips into the tabletop.
    const tiltMag = Math.hypot(nextX, nextY);
    const nextLift = tilt ? Math.min(0.24, tiltMag * 0.95) * entry.scale : 0;
    if (
      Math.abs(entry.hoverTargetX - nextX) < 1e-4 &&
      Math.abs(entry.hoverTargetY - nextY) < 1e-4 &&
      Math.abs(entry.hoverTargetLift - nextLift) < 1e-4
    ) {
      return false;
    }
    entry.hoverTargetX = nextX;
    entry.hoverTargetY = nextY;
    entry.hoverTargetLift = nextLift;
    return true;
  }

  /** Returns true while a live targeting pulse or hover-shift ease requires frames. */
  update(t: number, reducedMotion: boolean, dt = 1 / 60): boolean {
    let animating = false;
    const safeDt = Math.min(0.05, Math.max(0.001, dt));
    for (const entry of this.mounted.values()) {
      if (!reducedMotion && entry.gemAttachment) {
        // Update gem shimmer opportunistically on active frames without forcing idle 60/120fps burn.
        entry.gemAttachment.update(t);
      }
      if (reducedMotion) {
        entry.hoverRotX = 0;
        entry.hoverRotY = 0;
        entry.hoverLift = 0;
      } else {
        const isHovering =
          entry.hoverTargetX !== 0 ||
          entry.hoverTargetY !== 0 ||
          entry.hoverTargetLift !== 0;
        const ease = 1 - Math.exp(-safeDt * (isHovering ? 11 : 7));
        entry.hoverRotX += (entry.hoverTargetX - entry.hoverRotX) * ease;
        entry.hoverRotY += (entry.hoverTargetY - entry.hoverRotY) * ease;
        entry.hoverLift += (entry.hoverTargetLift - entry.hoverLift) * ease;
        const settledX = Math.abs(entry.hoverTargetX - entry.hoverRotX) <= 0.001;
        const settledY = Math.abs(entry.hoverTargetY - entry.hoverRotY) <= 0.001;
        const settledLift =
          Math.abs(entry.hoverTargetLift - entry.hoverLift) <= 0.001;
        if (settledX) entry.hoverRotX = entry.hoverTargetX;
        if (settledY) entry.hoverRotY = entry.hoverTargetY;
        if (settledLift) entry.hoverLift = entry.hoverTargetLift;
        if (!settledX || !settledY || !settledLift) {
          animating = true;
        }
      }
      entry.sealHolder.rotation.set(entry.hoverRotX, entry.hoverRotY, 0);
      entry.sealHolder.position.z = entry.hoverLift;
      const lit = entry.targeted || entry.targetable;
      const intensity = entry.targeted ? 0.84 : reducedMotion ? 0.38 : 0.38 + Math.sin(t * 4.2) * 0.1;
      if (entry.targetable && !entry.targeted && !reducedMotion) animating = true;
      for (const frame of entry.frame) {
        if (lit) frame.material.emissive.setHex(0xffbf59);
        else frame.material.emissive.copy(frame.base);
        frame.material.emissiveIntensity = lit ? intensity : frame.intensity;
      }
    }
    return animating;
  }

  getAnchor(seatId: string): SeatSealWorldAnchor | null {
    const entry = this.mounted.get(seatId);
    if (!entry) return null;
    return {
      x: entry.root.position.x,
      y: entry.root.position.y,
      z: entry.root.position.z,
      radiusWorld: entry.scale * 0.96,
      isViewer: entry.isViewer,
    };
  }

  dispose(): void {
    this.disposed = true;
    for (const seatId of [...this.mounted.keys()]) {
      this.removeEntry(seatId);
    }
  }
}
