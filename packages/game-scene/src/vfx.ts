import * as THREE from "three";

/** World-plane coordinate on the tabletop (`y = 0`). */
export type TablePoint = {
  x: number;
  z: number;
};

export type VfxImpactTier = "subtle" | "standard" | "heavy" | "epic";

export type BoardWipeVariant = "destroy" | "exile" | "bounce";

/** Discriminated 3D VFX event emitted during gameplay or dev-director testing. */
export type SceneEffectEvent =
  | {
      kind: "card-play";
      at: TablePoint;
      colorHex?: number | undefined;
      impactTier?: VfxImpactTier | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "spell-cast";
      from: TablePoint;
      to: TablePoint;
      colorHex?: number | undefined;
      impactTier?: VfxImpactTier | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "combat-strike";
      from: TablePoint;
      to: TablePoint;
      amount?: number | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "damage-hit";
      at: TablePoint;
      amount: number;
      impactTier?: VfxImpactTier | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "life-gain";
      at: TablePoint;
      amount?: number | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "mana-tap";
      at: TablePoint;
      colorHex?: number | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "stack-resolve";
      at: TablePoint;
      colorHex?: number | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "counterspell";
      at: TablePoint;
      delay?: number | undefined;
    }
  | {
      kind: "turn-start";
      at: TablePoint;
      colorHex?: number | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "card-destroy";
      at: TablePoint;
      colorHex?: number | undefined;
      impactTier?: VfxImpactTier | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "card-exile";
      at: TablePoint;
      impactTier?: VfxImpactTier | undefined;
      delay?: number | undefined;
    }
  | {
      kind: "card-bounce";
      at: TablePoint;
      delay?: number | undefined;
    }
  | {
      kind: "board-wipe";
      variant: BoardWipeVariant;
      epicenter: TablePoint;
      targets: readonly TablePoint[];
      delay?: number | undefined;
    };

/** Soft tabletop radial light bloom (replaces harsh flat geometric rings). */
type BloomEffect = {
  kind: "bloom";
  mesh: THREE.Mesh;
  material: THREE.MeshBasicMaterial;
  age: number;
  delay: number;
  duration: number;
  startScale: number;
  endScale: number;
  baseOpacity: number;
  pulse: boolean;
};

/** Tight crossed-blade star flash for impacts and counterspells. */
type GlintEffect = {
  kind: "glint";
  group: THREE.Group;
  material: THREE.MeshBasicMaterial;
  age: number;
  delay: number;
  duration: number;
  peakScale: number;
  baseOpacity: number;
  spin: number;
};

/** Curved particle comet for spells (no 1-pixel wire lines). */
type CometEffect = {
  kind: "comet";
  head: THREE.Sprite;
  headMat: THREE.SpriteMaterial;
  trailPoints: THREE.Points;
  trailGeo: THREE.BufferGeometry;
  trailMat: THREE.PointsMaterial;
  from: THREE.Vector3;
  to: THREE.Vector3;
  peakY: number;
  age: number;
  delay: number;
  duration: number;
};

/** Fine physical spark / ember / dust burst. */
type SparkBurstEffect = {
  kind: "sparks";
  points: THREE.Points;
  geometry: THREE.BufferGeometry;
  material: THREE.PointsMaterial;
  velocities: Float32Array;
  count: number;
  age: number;
  delay: number;
  duration: number;
  gravity: number;
  baseOpacity: number;
  /** Air drag per second; kinetic motes shed speed quickly. */
  drag: number;
  /** Lowest height a mote may reach (the mat surface). */
  floor: number;
};

/** Brief warm point light at a collision seam. Lights the real card and mat. */
type ImpactFlash = {
  light: THREE.PointLight;
  age: number;
  delay: number;
  duration: number;
  peak: number;
  decay: number;
  active: boolean;
};

/** Collision seam of a physical card strike. */
export type ImpactSeam = {
  /** Contact point in world space. */
  at: { x: number; y: number; z: number };
  /** Horizontal unit strike direction (attacker to defender). */
  dir: { x: number; z: number };
  /** Length of the contact edge, world units. */
  span: number;
  /** Light strength in [0, 1]. */
  flash: number;
  /** Kinetic spark count. */
  sparks: number;
  /** Seconds until contact. */
  delay?: number | undefined;
};

type ActiveEffect =
  | BloomEffect
  | GlintEffect
  | CometEffect
  | SparkBurstEffect;

const MAX_SPARK_COUNT = 28;
const IMPACT_FLASH_COUNT = 2;
const IMPACT_FLASH_HEX = 0xffb46e;
const IMPACT_SPARK_HEX = 0xffdcae;
const IMPACT_DUST_HEX = 0xcdb99b;
const MAT_SURFACE_Y = 0.18;
const COMET_TRAIL_COUNT = 16;
const MAX_POOLED_BLOOMS = 24;
const MAX_POOLED_GLINTS = 12;
const MAX_POOLED_COMETS = 8;
const MAX_POOLED_SPARKS = 20;

const DEFAULT_GOLD = 0xe7cf9f;
const DEFAULT_ARC = 0x7ec8f2;
const DEFAULT_DAMAGE = 0xe55d4c;
const DEFAULT_COUNTER = 0xa8d4ff;
const DEFAULT_LIFE_GAIN = 0x8ad9a4;
const DEFAULT_DESTROY = 0xf06d32;
const DEFAULT_EXILE = 0xd7c7ff;
const DEFAULT_BOUNCE = 0x8cdff2;

function createGlowSpriteTexture(): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const h = size / 2;
  const grad = ctx.createRadialGradient(h, h, 0, h, h, h);
  grad.addColorStop(0, "rgba(255, 255, 255, 1)");
  grad.addColorStop(0.24, "rgba(255, 255, 255, 0.78)");
  grad.addColorStop(0.58, "rgba(255, 255, 255, 0.16)");
  grad.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  return tex;
}

/** Soft, organic tabletop light pool — no hard circle or bullseye bands. */
function createSoftBloomTexture(): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const size = 128;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const h = size / 2;
  const grad = ctx.createRadialGradient(h, h, 0, h, h, h);
  grad.addColorStop(0, "rgba(255, 255, 255, 0.75)");
  grad.addColorStop(0.32, "rgba(255, 255, 255, 0.32)");
  grad.addColorStop(0.68, "rgba(255, 255, 255, 0.06)");
  grad.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  return tex;
}

/** Tapered diamond flare blade for crisp impact & counterspell glints. */
function createGlintBladeTexture(): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const w = 128;
  const h = 32;
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const grad = ctx.createRadialGradient(w / 2, h / 2, 1, w / 2, h / 2, w / 2);
  grad.addColorStop(0, "rgba(255, 255, 255, 1)");
  grad.addColorStop(0.35, "rgba(255, 255, 255, 0.55)");
  grad.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.save();
  ctx.translate(w / 2, h / 2);
  ctx.scale(1, 0.24);
  ctx.translate(-w / 2, -h / 2);
  ctx.fillStyle = grad;
  ctx.fillRect(0, -h * 2, w, h * 5);
  ctx.restore();
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  return tex;
}

function tierScale(tier: VfxImpactTier | undefined): {
  scale: number;
  sparks: number;
  duration: number;
} {
  switch (tier) {
    case "epic":
      return { scale: 1.35, sparks: 18, duration: 1.15 };
    case "heavy":
      return { scale: 1.15, sparks: 13, duration: 1.05 };
    case "subtle":
      return { scale: 0.78, sparks: 5, duration: 0.8 };
    case "standard":
    default:
      return { scale: 1.0, sparks: 9, duration: 1.0 };
  }
}

export type VfxDiagnosticsSnapshot = {
  readonly activeEffects: number;
  readonly activeFlashes: number;
  readonly groupChildren: number;
  readonly pooledBlooms: number;
  readonly pooledGlints: number;
  readonly pooledComets: number;
  readonly pooledSparks: number;
  readonly allocatedGeometries: number;
  readonly allocatedMaterials: number;
  readonly allocatedTextures: number;
  readonly liveGeometries: number;
  readonly liveMaterials: number;
  readonly liveTextures: number;
  readonly disposed: boolean;
};

/**
 * Restrained, high-craft 3D tabletop micro-VFX manager.
 *
 * Keeps the physical 3D cards and playmats as the hero: uses soft localized
 * light blooms, crisp spark sprays, particle comets, star glints, and subtle
 * directional board-wipe sweeps instead of heavy geometric rings or cones.
 * Strictly event-driven so the scene's on-demand loop sleeps whenever idle.
 */
export class SceneVfxManager {
  readonly group = new THREE.Group();
  private readonly planeGeo: THREE.PlaneGeometry;
  private readonly bladeGeo: THREE.PlaneGeometry;
  private readonly glowTex: THREE.CanvasTexture | null;
  private readonly bloomTex: THREE.CanvasTexture | null;
  private readonly bladeTex: THREE.CanvasTexture | null;
  private readonly active: ActiveEffect[] = [];
  private readonly bloomPool: BloomEffect[] = [];
  private readonly glintPool: GlintEffect[] = [];
  private readonly cometPool: CometEffect[] = [];
  private readonly sparkPool: SparkBurstEffect[] = [];
  private readonly flashes: ImpactFlash[] = [];
  /** Impact lights stay mounted at zero intensity so no shader relinks on a hit. */
  readonly lights = new THREE.Group();
  private readonly scratchPos = new THREE.Vector3();
  private seed = 0x2f6b3a1d;
  private enabled = true;
  private reducedMotion = false;
  private fastMode = false;
  private disposed = false;
  private allocatedGeometries = 0;
  private allocatedMaterials = 0;
  private allocatedTextures = 0;
  private liveGeometries = 0;
  private liveMaterials = 0;
  private liveTextures = 0;

  constructor() {
    this.group.name = "spellwake-vfx";
    this.planeGeo = new THREE.PlaneGeometry(2, 2);
    this.planeGeo.rotateX(-Math.PI / 2);
    this.bladeGeo = new THREE.PlaneGeometry(2.8, 0.36);
    this.bladeGeo.rotateX(-Math.PI / 2);
    this.allocatedGeometries += 2;
    this.liveGeometries += 2;
    this.glowTex = createGlowSpriteTexture();
    this.bloomTex = createSoftBloomTexture();
    this.bladeTex = createGlintBladeTexture();
    if (this.glowTex) { this.allocatedTextures += 1; this.liveTextures += 1; }
    if (this.bloomTex) { this.allocatedTextures += 1; this.liveTextures += 1; }
    if (this.bladeTex) { this.allocatedTextures += 1; this.liveTextures += 1; }
    this.lights.name = "spellwake-impact-lights";
    for (let i = 0; i < IMPACT_FLASH_COUNT; i++) {
      const light = new THREE.PointLight(IMPACT_FLASH_HEX, 0, 9, 2);
      light.castShadow = false;
      this.lights.add(light);
      this.flashes.push({ light, age: 0, delay: 0, duration: 0, peak: 0, decay: 0.08, active: false });
    }
  }

  /** Deterministic pseudo-random in [0, 1) so captures and replays match. */
  private rand(): number {
    this.seed = (Math.imul(this.seed, 1664525) + 1013904223) >>> 0;
    return this.seed / 4294967296;
  }

  /** Update graphics, reduced-motion, and Spike Fast Mode gates. */
  configure(options: {
    enabled: boolean;
    reducedMotion: boolean;
    fastMode?: boolean | undefined;
  }): void {
    this.enabled = options.enabled;
    this.reducedMotion = options.reducedMotion;
    this.fastMode = Boolean(options.fastMode);
    if (!this.enabled || this.reducedMotion) {
      this.clear();
    }
  }

  /** Whether any transient effect is currently animating. */
  get hasActive(): boolean {
    return this.active.length > 0 || this.flashes.some((flash) => flash.active);
  }

  /** Read-only resource and pool diagnostics for automated zero-leak soak tests. */
  getDiagnostics(): VfxDiagnosticsSnapshot {
    let activeFlashes = 0;
    for (const flash of this.flashes) {
      if (flash.active) activeFlashes += 1;
    }
    return {
      activeEffects: this.active.length,
      activeFlashes,
      groupChildren: this.group.children.length,
      pooledBlooms: this.bloomPool.length,
      pooledGlints: this.glintPool.length,
      pooledComets: this.cometPool.length,
      pooledSparks: this.sparkPool.length,
      allocatedGeometries: this.allocatedGeometries,
      allocatedMaterials: this.allocatedMaterials,
      allocatedTextures: this.allocatedTextures,
      liveGeometries: this.liveGeometries,
      liveMaterials: this.liveMaterials,
      liveTextures: this.liveTextures,
      disposed: this.disposed,
    };
  }

  /**
   * Physical contact cue for a card strike: a short warm light on the real
   * card edges and mat, tight kinetic motes thrown sideways along the seam,
   * and a little mat dust. No rings, cones, streaks or starbursts.
   */
  impact(seam: ImpactSeam): boolean {
    if (this.disposed || !this.enabled || this.reducedMotion) return false;
    // Callers pass schedule times that already include Spike Fast Mode.
    const delay = Math.max(0, seam.delay ?? 0);
    const flash = Math.min(1, Math.max(0, seam.flash));
    const { at, span } = seam;
    const len = Math.hypot(seam.dir.x, seam.dir.z) || 1;
    const dx = seam.dir.x / len;
    const dz = seam.dir.z / len;
    // Tangent along the contact edge.
    const tx = -dz;
    const tz = dx;

    const slot =
      this.flashes.find((f) => !f.active) ??
      this.flashes.reduce((a, b) => (a.age - a.delay > b.age - b.delay ? a : b));
    slot.active = true;
    slot.age = 0;
    slot.delay = delay;
    slot.duration = this.speedAdjusted(0.3);
    // Small hits glint; heavy hits flare. Kept well under a blown-out hotspot.
    slot.peak = 3 + 24 * flash ** 1.5;
    slot.decay = this.speedAdjusted(0.05 + 0.05 * flash);
    // High enough over the seam to wash both card edges and the mat, not a
    // pinpoint hotspot on one face.
    slot.light.position.set(at.x, at.y + 1.05, at.z);
    slot.light.intensity = 0;

    const sparkCount = this.fastMode ? Math.ceil(seam.sparks * 0.6) : seam.sparks;
    const reach = 0.6 + 0.6 * flash;
    this.spawnMotes({
      count: sparkCount,
      colorHex: IMPACT_SPARK_HEX,
      size: 0.13 + 0.07 * flash,
      opacity: 0.95,
      duration: this.speedAdjusted(0.26 + 0.12 * flash),
      gravity: 12,
      drag: 4.2,
      blending: THREE.AdditiveBlending,
      delay,
      init: (pos, vel) => {
        const along = (this.rand() - 0.5) * span;
        const side = this.rand() < 0.5 ? -1 : 1;
        const tangential = side * (1.8 + this.rand() * 3.4) * reach;
        const forward = (0.4 + this.rand() * 1.6) * reach;
        pos.set(at.x + tx * along, at.y + 0.02 + this.rand() * 0.06, at.z + tz * along);
        vel.set(
          tx * tangential + dx * forward,
          (0.7 + this.rand() * 1.8) * reach,
          tz * tangential + dz * forward,
        );
      },
    });
    const dustCount = this.fastMode ? 3 : 4 + Math.round(4 * flash);
    this.spawnMotes({
      count: dustCount,
      colorHex: IMPACT_DUST_HEX,
      size: 0.5 + 0.3 * flash,
      opacity: 0.12 + 0.14 * flash,
      duration: this.speedAdjusted(0.55 + 0.25 * flash),
      gravity: -0.15,
      drag: 2.6,
      blending: THREE.NormalBlending,
      delay,
      init: (pos, vel) => {
        const along = (this.rand() - 0.5) * span * 1.1;
        const side = this.rand() < 0.5 ? -1 : 1;
        pos.set(at.x + tx * along + dx * 0.1, MAT_SURFACE_Y + 0.05, at.z + tz * along + dz * 0.1);
        vel.set(
          tx * side * (0.25 + this.rand() * 0.7) * reach + dx * 0.35 * reach,
          0.12 + this.rand() * 0.3 * reach,
          tz * side * (0.25 + this.rand() * 0.7) * reach + dz * 0.35 * reach,
        );
      },
    });
    return true;
  }

  private speedAdjusted(duration: number): number {
    return this.fastMode ? Math.max(0.14, duration * 0.48) : duration;
  }

  private delayAdjusted(delay: number | undefined): number {
    if (!delay || delay <= 0) return 0;
    return this.fastMode ? delay * 0.5 : delay;
  }

  /** Trigger a gameplay VFX event on the 3D tabletop. */
  trigger(event: SceneEffectEvent): boolean {
    if (this.disposed || !this.enabled || this.reducedMotion) {
      return false;
    }

    const baseDelay = this.delayAdjusted(event.delay);

    switch (event.kind) {
      case "card-play": {
        const cfg = tierScale(event.impactTier ?? "standard");
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnBloom(
          event.at,
          color,
          this.speedAdjusted(0.32 * cfg.duration),
          0.95,
          2.05 * cfg.scale,
          event.impactTier === "subtle" ? 0.24 : 0.42,
          baseDelay,
          false,
        );
        if (event.impactTier === "heavy" || event.impactTier === "epic") {
          this.spawnSparks(
            event.at,
            color,
            this.fastMode ? 5 : cfg.sparks,
            this.speedAdjusted(0.46),
            2.2 * cfg.scale,
            4.8,
            0.22,
            baseDelay,
          );
        }
        return true;
      }

      case "mana-tap": {
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnBloom(
          event.at,
          color,
          this.speedAdjusted(0.26),
          0.7,
          1.6,
          0.32,
          baseDelay,
          true,
        );
        this.spawnSparks(
          event.at,
          color,
          this.fastMode ? 4 : 6,
          this.speedAdjusted(0.32),
          1.35,
          -1.6,
          0.16,
          baseDelay,
        );
        return true;
      }

      case "damage-hit": {
        const inferredTier: VfxImpactTier =
          event.impactTier ??
          (event.amount >= 8
            ? "epic"
            : event.amount >= 4
              ? "heavy"
              : "standard");
        const cfg = tierScale(inferredTier);
        this.spawnGlint(
          event.at,
          0xffc299,
          this.speedAdjusted(0.24 * cfg.duration),
          1.15 * cfg.scale,
          0.85,
          baseDelay,
        );
        this.spawnBloom(
          event.at,
          DEFAULT_DAMAGE,
          this.speedAdjusted(0.34 * cfg.duration),
          0.7,
          2.2 * cfg.scale,
          0.48,
          baseDelay,
          false,
        );
        this.spawnSparks(
          event.at,
          DEFAULT_DAMAGE,
          this.fastMode ? 6 : cfg.sparks,
          this.speedAdjusted(0.42 * cfg.duration),
          3.4 * cfg.scale,
          8.5,
          0.22,
          baseDelay,
        );
        return true;
      }

      case "life-gain": {
        this.spawnBloom(
          event.at,
          DEFAULT_LIFE_GAIN,
          this.speedAdjusted(0.46),
          0.8,
          2.1,
          0.36,
          baseDelay,
          true,
        );
        this.spawnSparks(
          event.at,
          DEFAULT_LIFE_GAIN,
          this.fastMode ? 5 : 9,
          this.speedAdjusted(0.52),
          1.4,
          -2.4,
          0.18,
          baseDelay,
        );
        return true;
      }

      case "spell-cast": {
        const cfg = tierScale(event.impactTier ?? "standard");
        const color = event.colorHex ?? DEFAULT_ARC;
        const dur = this.speedAdjusted(0.42 * cfg.duration);
        this.spawnComet(event.from, event.to, color, dur, 2.6 * cfg.scale, baseDelay);
        this.spawnBloom(
          event.to,
          color,
          this.speedAdjusted(0.32),
          0.55,
          1.75 * cfg.scale,
          0.36,
          baseDelay + dur * 0.72,
          false,
        );
        return true;
      }

      case "combat-strike": {
        // Standalone strike cue (developer tools): the seam sits just short of
        // the defender. Live attacks call `impact` with exact card geometry.
        const amount = Math.max(1, event.amount ?? 3);
        const weight = Math.min(1, (amount - 1) / 6);
        const dx = event.to.x - event.from.x;
        const dz = event.to.z - event.from.z;
        const len = Math.hypot(dx, dz) || 1;
        const back = Math.min(1.6, len * 0.4);
        return this.impact({
          at: { x: event.to.x - (dx / len) * back, y: 0.3, z: event.to.z - (dz / len) * back },
          dir: { x: dx / len, z: dz / len },
          span: 2,
          flash: 0.35 + 0.65 * weight,
          sparks: Math.round(6 + 12 * weight),
          delay: baseDelay,
        });
      }

      case "stack-resolve": {
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnBloom(
          event.at,
          color,
          this.speedAdjusted(0.34),
          0.7,
          1.9,
          0.28,
          baseDelay,
          true,
        );
        return true;
      }

      case "counterspell": {
        // Crisp crystalline star fracture glint + fine frost flecks (no neon donut).
        this.spawnGlint(
          event.at,
          0xe2f0ff,
          this.speedAdjusted(0.32),
          1.45,
          0.95,
          baseDelay,
        );
        this.spawnBloom(
          event.at,
          DEFAULT_COUNTER,
          this.speedAdjusted(0.34),
          0.5,
          2.0,
          0.42,
          baseDelay,
          true,
        );
        this.spawnSparks(
          event.at,
          DEFAULT_COUNTER,
          this.fastMode ? 7 : 14,
          this.speedAdjusted(0.42),
          3.4,
          5.2,
          0.2,
          baseDelay,
        );
        return true;
      }

      case "turn-start": {
        this.spawnBloom(
          event.at,
          event.colorHex ?? DEFAULT_GOLD,
          this.speedAdjusted(0.5),
          1.1,
          3.2,
          0.22,
          baseDelay,
          true,
        );
        return true;
      }

      case "card-destroy": {
        // Localized ember glow on the playmat beneath the burning card mesh (card-departure handles the card itself).
        const cfg = tierScale(event.impactTier ?? "standard");
        const color = event.colorHex ?? DEFAULT_DESTROY;
        this.spawnBloom(
          event.at,
          color,
          this.speedAdjusted(0.44 * cfg.duration),
          0.65,
          1.85 * cfg.scale,
          0.38,
          baseDelay,
          true,
        );
        return true;
      }

      case "card-exile": {
        // Soft pale-violet mist glint beneath the levitating & vaporizing card mesh (no cones!).
        const cfg = tierScale(event.impactTier ?? "standard");
        this.spawnBloom(
          event.at,
          DEFAULT_EXILE,
          this.speedAdjusted(0.5 * cfg.duration),
          0.6,
          1.75 * cfg.scale,
          0.34,
          baseDelay,
          true,
        );
        return true;
      }

      case "card-bounce": {
        this.spawnBloom(
          event.at,
          DEFAULT_BOUNCE,
          this.speedAdjusted(0.28),
          0.6,
          1.5,
          0.26,
          baseDelay,
          true,
        );
        return true;
      }

      case "board-wipe": {
        // Subtle localized embers/dust across wiped cards — no rectangular sweep bar or concentric rings.
        const color =
          event.variant === "exile"
            ? DEFAULT_EXILE
            : event.variant === "bounce"
              ? DEFAULT_BOUNCE
              : DEFAULT_DESTROY;
        const pts = event.targets.length > 0 ? event.targets : [event.epicenter];
        for (const pt of pts.slice(0, 12)) {
          const waveFrac = Math.min(1, Math.max(0, (10.5 - pt.z) / 21.0));
          const cardDelay = baseDelay + waveFrac * 0.42;
          this.spawnBloom(
            pt,
            color,
            this.speedAdjusted(0.42),
            0.55,
            1.65,
            event.variant === "exile" ? 0.26 : 0.32,
            cardDelay,
            true,
          );
          this.spawnSparks(
            pt,
            event.variant === "exile" ? 0xe8dcff : 0xff9f54,
            this.fastMode ? 4 : 7,
            this.speedAdjusted(0.56),
            event.variant === "exile" ? 1.15 : 1.75,
            event.variant === "exile" ? -2.2 : -1.4,
            0.16,
            cardDelay,
          );
        }
        return true;
      }
    }
  }

  /** Advance active effects by `dt` seconds and recycle finished ones. */
  step(dt: number): void {
    for (const flash of this.flashes) {
      if (!flash.active) continue;
      flash.age += dt;
      const t = flash.age - flash.delay;
      if (t < 0) continue;
      if (t >= flash.duration) {
        flash.light.intensity = 0;
        flash.active = false;
        continue;
      }
      // Near-instant strike, then a fast exponential fall like a real flare.
      const attack = Math.min(1, t / 0.008);
      const tail = 1 - Math.max(0, (t - flash.duration * 0.7) / (flash.duration * 0.3));
      flash.light.intensity = flash.peak * attack * Math.exp(-t / flash.decay) * tail;
    }
    if (this.active.length === 0) return;

    for (let i = this.active.length - 1; i >= 0; i--) {
      const fx = this.active[i]!;
      fx.age += dt;

      if (fx.kind === "bloom") {
        if (fx.age < fx.delay) {
          fx.mesh.visible = false;
          continue;
        }
        fx.mesh.visible = true;
        const t = Math.min(1, (fx.age - fx.delay) / fx.duration);
        const eased = 1 - Math.pow(1 - t, 3);
        const scale = THREE.MathUtils.lerp(fx.startScale, fx.endScale, eased);
        fx.mesh.scale.setScalar(scale);
        fx.material.opacity = fx.pulse
          ? fx.baseOpacity * Math.sin(t * Math.PI)
          : fx.baseOpacity * (1 - t) * (1 - t);
        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      } else if (fx.kind === "glint") {
        if (fx.age < fx.delay) {
          fx.group.visible = false;
          continue;
        }
        fx.group.visible = true;
        const t = Math.min(1, (fx.age - fx.delay) / fx.duration);
        const env = Math.sin(Math.pow(t, 0.55) * Math.PI);
        fx.group.scale.setScalar(Math.max(0.08, fx.peakScale * env));
        fx.group.rotation.y += fx.spin * dt;
        fx.material.opacity = fx.baseOpacity * env;
        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      } else if (fx.kind === "comet") {
        if (fx.age < fx.delay) {
          fx.head.visible = false;
          fx.trailPoints.visible = false;
          continue;
        }
        fx.head.visible = true;
        fx.trailPoints.visible = true;
        const t = Math.min(1, (fx.age - fx.delay) / fx.duration);
        const pos = this.scratchPos.lerpVectors(fx.from, fx.to, t);
        pos.y = 0.34 + Math.sin(t * Math.PI) * fx.peakY;
        fx.head.position.copy(pos);
        const fade = t < 0.78 ? 1 : (1 - t) / 0.22;
        fx.headMat.opacity = 0.92 * fade;
        fx.trailMat.opacity = 0.65 * fade;

        const attr = fx.trailGeo.getAttribute("position") as THREE.BufferAttribute;
        for (let s = 0; s < COMET_TRAIL_COUNT; s++) {
          const lag = (s / COMET_TRAIL_COUNT) * 0.28;
          const u = Math.max(0, t - lag);
          const jitter = ((s * 17) % 7 - 3) * 0.025 * (s / COMET_TRAIL_COUNT);
          const tx = THREE.MathUtils.lerp(fx.from.x, fx.to.x, u) + jitter;
          const tz = THREE.MathUtils.lerp(fx.from.z, fx.to.z, u) - jitter;
          const ty = 0.34 + Math.sin(u * Math.PI) * fx.peakY;
          attr.setXYZ(s, tx, ty, tz);
        }
        attr.needsUpdate = true;

        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      } else {
        if (fx.age < fx.delay) {
          fx.points.visible = false;
          continue;
        }
        fx.points.visible = true;
        const elapsed = fx.age - fx.delay;
        const stepDt = Math.min(dt, elapsed);
        const t = Math.min(1, elapsed / fx.duration);
        const attr = fx.geometry.getAttribute("position") as THREE.BufferAttribute;
        const keep = fx.drag > 0 ? Math.exp(-fx.drag * stepDt) : 1;
        for (let p = 0; p < fx.count; p++) {
          const vx = fx.velocities[p * 3]! * keep;
          let vy = fx.velocities[p * 3 + 1]! * keep - fx.gravity * stepDt;
          const vz = fx.velocities[p * 3 + 2]! * keep;
          let y = attr.getY(p) + vy * stepDt;
          if (y < fx.floor) {
            // Skitter along the mat rather than sinking into it.
            y = fx.floor;
            vy = Math.abs(vy) * 0.25;
          }
          fx.velocities[p * 3] = vx;
          fx.velocities[p * 3 + 1] = vy;
          fx.velocities[p * 3 + 2] = vz;
          attr.setXYZ(p, attr.getX(p) + vx * stepDt, y, attr.getZ(p) + vz * stepDt);
        }
        attr.needsUpdate = true;
        fx.material.opacity = fx.baseOpacity * (1 - t * t);

        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      }
    }
  }

  private releaseEffect(fx: ActiveEffect): void {
    if (fx.kind === "bloom") {
      fx.mesh.visible = false;
      fx.mesh.removeFromParent();
      if (this.bloomPool.length < MAX_POOLED_BLOOMS) this.bloomPool.push(fx);
      else {
        fx.material.dispose();
        this.liveMaterials = Math.max(0, this.liveMaterials - 1);
      }
    } else if (fx.kind === "glint") {
      fx.group.visible = false;
      fx.group.removeFromParent();
      if (this.glintPool.length < MAX_POOLED_GLINTS) this.glintPool.push(fx);
      else {
        fx.material.dispose();
        this.liveMaterials = Math.max(0, this.liveMaterials - 1);
      }
    } else if (fx.kind === "comet") {
      fx.head.visible = false;
      fx.trailPoints.visible = false;
      fx.head.removeFromParent();
      fx.trailPoints.removeFromParent();
      if (this.cometPool.length < MAX_POOLED_COMETS) this.cometPool.push(fx);
      else {
        fx.headMat.dispose();
        fx.trailMat.dispose();
        fx.trailGeo.dispose();
        this.liveMaterials = Math.max(0, this.liveMaterials - 2);
        this.liveGeometries = Math.max(0, this.liveGeometries - 1);
      }
    } else {
      fx.points.visible = false;
      fx.points.removeFromParent();
      if (this.sparkPool.length < MAX_POOLED_SPARKS) this.sparkPool.push(fx);
      else {
        fx.geometry.dispose();
        fx.material.dispose();
        this.liveGeometries = Math.max(0, this.liveGeometries - 1);
        this.liveMaterials = Math.max(0, this.liveMaterials - 1);
      }
    }
  }

  private destroyEffect(fx: ActiveEffect): void {
    if (fx.kind === "bloom") {
      fx.mesh.removeFromParent();
      fx.material.dispose();
      this.liveMaterials = Math.max(0, this.liveMaterials - 1);
    } else if (fx.kind === "glint") {
      fx.group.removeFromParent();
      fx.material.dispose();
      this.liveMaterials = Math.max(0, this.liveMaterials - 1);
    } else if (fx.kind === "comet") {
      fx.head.removeFromParent();
      fx.trailPoints.removeFromParent();
      fx.headMat.dispose();
      fx.trailMat.dispose();
      fx.trailGeo.dispose();
      this.liveMaterials = Math.max(0, this.liveMaterials - 2);
      this.liveGeometries = Math.max(0, this.liveGeometries - 1);
    } else {
      fx.points.removeFromParent();
      fx.geometry.dispose();
      fx.material.dispose();
      this.liveGeometries = Math.max(0, this.liveGeometries - 1);
      this.liveMaterials = Math.max(0, this.liveMaterials - 1);
    }
  }

  clear(): void {
    for (const fx of this.active) this.releaseEffect(fx);
    this.active.length = 0;
    for (const flash of this.flashes) {
      flash.active = false;
      flash.light.intensity = 0;
    }
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const fx of this.active) this.destroyEffect(fx);
    this.active.length = 0;
    for (const fx of this.bloomPool) this.destroyEffect(fx);
    this.bloomPool.length = 0;
    for (const fx of this.glintPool) this.destroyEffect(fx);
    this.glintPool.length = 0;
    for (const fx of this.cometPool) this.destroyEffect(fx);
    this.cometPool.length = 0;
    for (const fx of this.sparkPool) this.destroyEffect(fx);
    this.sparkPool.length = 0;
    this.planeGeo.dispose();
    this.bladeGeo.dispose();
    this.liveGeometries = Math.max(0, this.liveGeometries - 2);
    if (this.glowTex) { this.glowTex.dispose(); this.liveTextures = Math.max(0, this.liveTextures - 1); }
    if (this.bloomTex) { this.bloomTex.dispose(); this.liveTextures = Math.max(0, this.liveTextures - 1); }
    if (this.bladeTex) { this.bladeTex.dispose(); this.liveTextures = Math.max(0, this.liveTextures - 1); }
    for (const flash of this.flashes) flash.light.dispose();
    this.flashes.length = 0;
    this.lights.removeFromParent();
    this.group.removeFromParent();
  }

  private spawnMotes(options: {
    count: number;
    colorHex: number;
    size: number;
    opacity: number;
    duration: number;
    gravity: number;
    drag: number;
    blending: THREE.Blending;
    delay: number;
    init: (pos: THREE.Vector3, vel: THREE.Vector3) => void;
  }): void {
    const count = Math.max(1, Math.min(MAX_SPARK_COUNT, Math.round(options.count)));
    const fx = this.acquireSparks();
    fx.count = count;
    fx.age = 0;
    fx.delay = options.delay;
    fx.duration = options.duration;
    fx.gravity = options.gravity;
    fx.drag = options.drag;
    fx.floor = MAT_SURFACE_Y;
    fx.baseOpacity = options.opacity;
    fx.material.color.setHex(options.colorHex);
    fx.material.size = options.size;
    fx.material.opacity = options.opacity;
    fx.material.blending = options.blending;
    const attr = fx.geometry.getAttribute("position") as THREE.BufferAttribute;
    const pos = new THREE.Vector3();
    const vel = new THREE.Vector3();
    for (let i = 0; i < count; i++) {
      options.init(pos, vel);
      attr.setXYZ(i, pos.x, pos.y, pos.z);
      fx.velocities[i * 3] = vel.x;
      fx.velocities[i * 3 + 1] = vel.y;
      fx.velocities[i * 3 + 2] = vel.z;
    }
    attr.needsUpdate = true;
    fx.geometry.setDrawRange(0, count);
    fx.points.visible = options.delay <= 0;
    this.group.add(fx.points);
    this.active.push(fx);
  }

  private acquireSparks(): SparkBurstEffect {
    const pooled = this.sparkPool.pop();
    if (pooled) return pooled;
    const positions = new Float32Array(MAX_SPARK_COUNT * 3);
    const velocities = new Float32Array(MAX_SPARK_COUNT * 3);
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    const material = new THREE.PointsMaterial({
      color: 0xffffff,
      ...(this.glowTex ? { map: this.glowTex } : {}),
      size: 0.2,
      sizeAttenuation: true,
      transparent: true,
      opacity: 0.9,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
    });
    this.allocatedGeometries += 1;
    this.allocatedMaterials += 1;
    this.liveGeometries += 1;
    this.liveMaterials += 1;
    const points = new THREE.Points(geometry, material);
    points.frustumCulled = false;
    points.renderOrder = 12;
    return {
      kind: "sparks",
      points,
      geometry,
      material,
      velocities,
      count: 0,
      age: 0,
      delay: 0,
      duration: 0,
      gravity: 0,
      baseOpacity: 0.9,
      drag: 0,
      floor: 0.08,
    };
  }

  private spawnBloom(
    at: TablePoint,
    colorHex: number,
    duration: number,
    startScale: number,
    endScale: number,
    baseOpacity: number,
    delay = 0,
    pulse = false,
  ): void {
    const pooled = this.bloomPool.pop();
    let fx: BloomEffect;
    if (pooled) {
      fx = pooled;
      fx.material.color.setHex(colorHex);
      fx.material.opacity = baseOpacity;
      fx.age = 0;
      fx.delay = delay;
      fx.duration = duration;
      fx.startScale = startScale;
      fx.endScale = endScale;
      fx.baseOpacity = baseOpacity;
      fx.pulse = pulse;
    } else {
      const material = new THREE.MeshBasicMaterial({
        color: colorHex,
        ...(this.bloomTex ? { map: this.bloomTex } : {}),
        transparent: true,
        opacity: baseOpacity,
        depthWrite: false,
        side: THREE.DoubleSide,
        blending: THREE.AdditiveBlending,
      });
      this.allocatedMaterials += 1;
      this.liveMaterials += 1;
      const mesh = new THREE.Mesh(this.planeGeo, material);
      mesh.renderOrder = 7;
      fx = {
        kind: "bloom",
        mesh,
        material,
        age: 0,
        delay,
        duration,
        startScale,
        endScale,
        baseOpacity,
        pulse,
      };
    }
    fx.mesh.position.set(at.x, 0.14, at.z);
    fx.mesh.scale.setScalar(startScale);
    fx.mesh.visible = delay <= 0;
    this.group.add(fx.mesh);
    this.active.push(fx);
  }

  private spawnGlint(
    at: TablePoint,
    colorHex: number,
    duration: number,
    peakScale: number,
    baseOpacity: number,
    delay = 0,
  ): void {
    const pooled = this.glintPool.pop();
    let fx: GlintEffect;
    if (pooled) {
      fx = pooled;
      fx.material.color.setHex(colorHex);
      fx.material.opacity = baseOpacity;
      fx.age = 0;
      fx.delay = delay;
      fx.duration = duration;
      fx.peakScale = peakScale;
      fx.baseOpacity = baseOpacity;
    } else {
      const group = new THREE.Group();
      const material = new THREE.MeshBasicMaterial({
        color: colorHex,
        ...(this.bladeTex ? { map: this.bladeTex } : {}),
        transparent: true,
        opacity: baseOpacity,
        depthWrite: false,
        side: THREE.DoubleSide,
        blending: THREE.AdditiveBlending,
      });
      this.allocatedMaterials += 1;
      this.liveMaterials += 1;
      const b1 = new THREE.Mesh(this.bladeGeo, material);
      const b2 = new THREE.Mesh(this.bladeGeo, material);
      b2.rotation.y = Math.PI / 2;
      b1.renderOrder = 12;
      b2.renderOrder = 12;
      group.add(b1, b2);
      fx = {
        kind: "glint",
        group,
        material,
        age: 0,
        delay,
        duration,
        peakScale,
        baseOpacity,
        spin: 0.9,
      };
    }
    fx.group.position.set(at.x, 0.42, at.z);
    fx.group.rotation.set(0, 0.35, 0);
    fx.group.scale.setScalar(0.1);
    fx.group.visible = delay <= 0;
    this.group.add(fx.group);
    this.active.push(fx);
  }

  private spawnComet(
    from: TablePoint,
    to: TablePoint,
    colorHex: number,
    duration: number,
    peakY: number,
    delay = 0,
  ): void {
    const pooled = this.cometPool.pop();
    let fx: CometEffect;
    if (pooled) {
      fx = pooled;
      fx.from.set(from.x, 0.34, from.z);
      fx.to.set(to.x, 0.34, to.z);
      fx.peakY = peakY;
      fx.age = 0;
      fx.delay = delay;
      fx.duration = duration;
      fx.headMat.color.setHex(0xffffff);
      fx.headMat.opacity = 0.92;
      fx.trailMat.color.setHex(colorHex);
      fx.trailMat.opacity = 0.65;
    } else {
      const start = new THREE.Vector3(from.x, 0.34, from.z);
      const end = new THREE.Vector3(to.x, 0.34, to.z);
      const headMat = new THREE.SpriteMaterial({
        color: 0xffffff,
        ...(this.glowTex ? { map: this.glowTex } : {}),
        transparent: true,
        opacity: 0.92,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      const head = new THREE.Sprite(headMat);
      head.scale.set(0.55, 0.55, 1);
      head.renderOrder = 12;

      const pts = new Float32Array(COMET_TRAIL_COUNT * 3);
      for (let i = 0; i < COMET_TRAIL_COUNT; i++) {
        pts[i * 3] = start.x;
        pts[i * 3 + 1] = start.y;
        pts[i * 3 + 2] = start.z;
      }
      const trailGeo = new THREE.BufferGeometry();
      trailGeo.setAttribute("position", new THREE.BufferAttribute(pts, 3));
      const trailMat = new THREE.PointsMaterial({
        color: colorHex,
        ...(this.glowTex ? { map: this.glowTex } : {}),
        size: 0.28,
        sizeAttenuation: true,
        transparent: true,
        opacity: 0.65,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      this.allocatedGeometries += 1;
      this.allocatedMaterials += 2;
      this.liveGeometries += 1;
      this.liveMaterials += 2;
      const trailPoints = new THREE.Points(trailGeo, trailMat);
      trailPoints.frustumCulled = false;
      trailPoints.renderOrder = 11;

      fx = {
        kind: "comet",
        head,
        headMat,
        trailPoints,
        trailGeo,
        trailMat,
        from: start,
        to: end,
        peakY,
        age: 0,
        delay,
        duration,
      };
    }
    fx.head.position.copy(fx.from);
    const visibleNow = delay <= 0;
    fx.head.visible = visibleNow;
    fx.trailPoints.visible = visibleNow;
    this.group.add(fx.trailPoints, fx.head);
    this.active.push(fx);
  }

  private spawnSparks(
    at: TablePoint,
    colorHex: number,
    count: number,
    duration: number,
    speed: number,
    gravity: number,
    size = 0.22,
    delay = 0,
  ): void {
    const safeCount = Math.max(4, Math.min(MAX_SPARK_COUNT, Math.round(count)));
    const pooled = this.sparkPool.pop();
    let fx: SparkBurstEffect;
    if (pooled) {
      fx = pooled;
      fx.count = safeCount;
      fx.age = 0;
      fx.delay = delay;
      fx.duration = duration;
      fx.gravity = gravity;
      fx.baseOpacity = 0.9;
      fx.drag = 0;
      fx.floor = 0.08;
      fx.material.color.setHex(colorHex);
      fx.material.size = size;
      fx.material.opacity = 0.9;
      fx.material.blending = THREE.AdditiveBlending;
    } else {
      const positions = new Float32Array(MAX_SPARK_COUNT * 3);
      const velocities = new Float32Array(MAX_SPARK_COUNT * 3);
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
      const material = new THREE.PointsMaterial({
        color: colorHex,
        ...(this.glowTex ? { map: this.glowTex } : {}),
        size,
        sizeAttenuation: true,
        transparent: true,
        opacity: 0.9,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      this.allocatedGeometries += 1;
      this.allocatedMaterials += 1;
      this.liveGeometries += 1;
      this.liveMaterials += 1;
      const points = new THREE.Points(geometry, material);
      points.frustumCulled = false;
      points.renderOrder = 12;
      fx = {
        kind: "sparks",
        points,
        geometry,
        material,
        velocities,
        count: safeCount,
        age: 0,
        delay,
        duration,
        gravity,
        baseOpacity: 0.9,
        drag: 0,
        floor: 0.08,
      };
    }
    const attr = fx.geometry.getAttribute("position") as THREE.BufferAttribute;
    for (let i = 0; i < safeCount; i++) {
      const angle = (i / safeCount) * Math.PI * 2 + ((i * 7) % 5) * 0.13;
      const radial = speed * (0.45 + ((i * 13) % 10) * 0.07);
      attr.setXYZ(
        i,
        at.x + Math.cos(angle) * 0.18,
        0.26,
        at.z + Math.sin(angle) * 0.18,
      );
      fx.velocities[i * 3] = Math.cos(angle) * radial;
      fx.velocities[i * 3 + 1] = speed * (0.65 + ((i * 17) % 7) * 0.08);
      fx.velocities[i * 3 + 2] = Math.sin(angle) * radial;
    }
    attr.needsUpdate = true;
    fx.geometry.setDrawRange(0, safeCount);
    fx.points.visible = delay <= 0;
    this.group.add(fx.points);
    this.active.push(fx);
  }
}
