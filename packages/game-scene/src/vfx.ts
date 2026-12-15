import * as THREE from "three";

/** World-plane coordinate on the tabletop (`y = 0`). */
export type TablePoint = {
  x: number;
  z: number;
};

export type VfxImpactTier = "subtle" | "standard" | "heavy" | "epic";

/** Discriminated 3D VFX event emitted during gameplay or dev-director testing. */
export type SceneEffectEvent =
  | {
      kind: "card-play";
      at: TablePoint;
      colorHex?: number | undefined;
      impactTier?: VfxImpactTier | undefined;
    }
  | {
      kind: "spell-cast";
      from: TablePoint;
      to: TablePoint;
      colorHex?: number | undefined;
      impactTier?: VfxImpactTier | undefined;
    }
  | {
      kind: "combat-strike";
      from: TablePoint;
      to: TablePoint;
      amount?: number | undefined;
    }
  | {
      kind: "damage-hit";
      at: TablePoint;
      amount: number;
      impactTier?: VfxImpactTier | undefined;
    }
  | {
      kind: "mana-tap";
      at: TablePoint;
      colorHex?: number | undefined;
    }
  | {
      kind: "stack-resolve";
      at: TablePoint;
      colorHex?: number | undefined;
    }
  | {
      kind: "counterspell";
      at: TablePoint;
    }
  | {
      kind: "turn-start";
      at: TablePoint;
      colorHex?: number | undefined;
    };

type RingEffect = {
  kind: "ring";
  mesh: THREE.Mesh;
  material: THREE.MeshBasicMaterial;
  age: number;
  delay: number;
  duration: number;
  startScale: number;
  endScale: number;
  baseOpacity: number;
  invert?: boolean;
};

type ArcEffect = {
  kind: "arc";
  head: THREE.Sprite;
  headMat: THREE.SpriteMaterial;
  halo: THREE.Sprite;
  haloMat: THREE.SpriteMaterial;
  trail: THREE.Line;
  trailMat: THREE.LineBasicMaterial;
  trailGeo: THREE.BufferGeometry;
  from: THREE.Vector3;
  to: THREE.Vector3;
  peakY: number;
  age: number;
  duration: number;
};

type SparkBurstEffect = {
  kind: "sparks";
  points: THREE.Points;
  geometry: THREE.BufferGeometry;
  material: THREE.PointsMaterial;
  velocities: Float32Array;
  count: number;
  age: number;
  duration: number;
  gravity: number;
  baseOpacity: number;
};

type ActiveEffect = RingEffect | ArcEffect | SparkBurstEffect;

const MAX_SPARK_COUNT = 36;
const ARC_SEGMENTS = 22;
const MAX_POOLED_RINGS = 24;
const MAX_POOLED_ARCS = 12;
const MAX_POOLED_SPARKS = 16;

function createGlowSpriteTexture(): THREE.CanvasTexture | null {
  if (typeof document === "undefined") return null;
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  const half = size / 2;
  const grad = ctx.createRadialGradient(half, half, 0, half, half, half);
  grad.addColorStop(0, "rgba(255, 255, 255, 1)");
  grad.addColorStop(0.32, "rgba(255, 255, 255, 0.85)");
  grad.addColorStop(0.68, "rgba(255, 255, 255, 0.25)");
  grad.addColorStop(1, "rgba(255, 255, 255, 0)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  const tex = new THREE.CanvasTexture(canvas);
  tex.needsUpdate = true;
  return tex;
}

const DEFAULT_GOLD = 0xe7cf9f;
const DEFAULT_ARC = 0x7fe9e0;
const DEFAULT_COMBAT = 0xee8a63;
const DEFAULT_DAMAGE = 0xed6a5e;
const DEFAULT_COUNTER = 0x8db8ff;

function tierScale(tier: VfxImpactTier | undefined): {
  scale: number;
  sparks: number;
  duration: number;
} {
  switch (tier) {
    case "epic":
      return { scale: 1.45, sparks: 28, duration: 1.2 };
    case "heavy":
      return { scale: 1.2, sparks: 18, duration: 1.08 };
    case "subtle":
      return { scale: 0.78, sparks: 6, duration: 0.78 };
    case "standard":
    default:
      return { scale: 1.0, sparks: 12, duration: 1.0 };
  }
}

/**
 * Tactile, impact-scaled 3D gameplay VFX manager.
 *
 * Strictly event-driven: zero continuous ambient particles or dust motes.
 * Reports `hasActive` so the scene's on-demand render loop sleeps whenever
 * effects settle, and honors `reducedMotion`, `fastMode` (Spike Fast Mode),
 * and `Potato` graphics mode.
 */
export class SceneVfxManager {
  readonly group = new THREE.Group();
  private readonly ringGeo: THREE.RingGeometry;
  private readonly glowTex: THREE.CanvasTexture | null;
  private readonly active: ActiveEffect[] = [];
  private readonly ringPool: RingEffect[] = [];
  private readonly arcPool: ArcEffect[] = [];
  private readonly sparkPool: SparkBurstEffect[] = [];
  private readonly scratchPos = new THREE.Vector3();
  private enabled = true;
  private reducedMotion = false;
  private fastMode = false;
  private disposed = false;

  constructor() {
    this.group.name = "spellwake-vfx";
    this.ringGeo = new THREE.RingGeometry(0.72, 1.0, 40);
    this.ringGeo.rotateX(-Math.PI / 2);
    this.glowTex = createGlowSpriteTexture();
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
    return this.active.length > 0;
  }

  private speedAdjusted(duration: number): number {
    return this.fastMode ? Math.max(0.14, duration * 0.45) : duration;
  }

  /** Trigger a gameplay VFX event on the 3D tabletop. */
  trigger(event: SceneEffectEvent): boolean {
    if (this.disposed || !this.enabled || this.reducedMotion) {
      return false;
    }

    switch (event.kind) {
      case "card-play": {
        const cfg = tierScale(event.impactTier ?? "standard");
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnRing(
          event.at,
          color,
          this.speedAdjusted(0.42 * cfg.duration),
          1.15,
          3.45 * cfg.scale,
          0.74,
          0,
        );
        if (event.impactTier === "heavy" || event.impactTier === "epic") {
          this.spawnRing(
            event.at,
            0xfff0c8,
            this.speedAdjusted(0.54 * cfg.duration),
            0.8,
            4.6 * cfg.scale,
            0.48,
            0.06,
          );
          this.spawnSparks(
            event.at,
            color,
            this.fastMode ? Math.ceil(cfg.sparks * 0.5) : cfg.sparks,
            this.speedAdjusted(0.55),
            3.2 * cfg.scale,
            6.5,
          );
        }
        return true;
      }

      case "mana-tap": {
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnRing(
          event.at,
          color,
          this.speedAdjusted(0.32),
          0.85,
          2.45,
          0.58,
          0,
        );
        this.spawnSparks(
          event.at,
          color,
          this.fastMode ? 4 : 8,
          this.speedAdjusted(0.36),
          1.8,
          2.2,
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
        const scale = Math.min(5.6, (2.2 + Math.max(1, event.amount) * 0.35) * cfg.scale);
        this.spawnRing(
          event.at,
          DEFAULT_DAMAGE,
          this.speedAdjusted(0.45 * cfg.duration),
          0.85,
          scale,
          0.88,
          0,
        );
        this.spawnRing(
          event.at,
          0xffc39c,
          this.speedAdjusted(0.36 * cfg.duration),
          0.6,
          scale * 0.65,
          0.62,
          0.04,
        );
        this.spawnSparks(
          event.at,
          DEFAULT_DAMAGE,
          this.fastMode ? Math.ceil(cfg.sparks * 0.5) : cfg.sparks,
          this.speedAdjusted(0.48 * cfg.duration),
          4.2 * cfg.scale,
          9.5,
        );
        return true;
      }

      case "spell-cast": {
        const cfg = tierScale(event.impactTier ?? "standard");
        const color = event.colorHex ?? DEFAULT_ARC;
        const arcDur = this.speedAdjusted(0.5 * cfg.duration);
        this.spawnArc(event.from, event.to, color, arcDur, 3.8 * cfg.scale);
        this.spawnRing(
          event.from,
          color,
          this.speedAdjusted(0.32),
          0.7,
          2.2,
          0.5,
          0,
        );
        this.spawnRing(
          event.to,
          color,
          this.speedAdjusted(0.46 * cfg.duration),
          0.7,
          3.3 * cfg.scale,
          0.72,
          arcDur * 0.65,
        );
        this.spawnSparks(
          event.to,
          color,
          this.fastMode ? Math.ceil(cfg.sparks * 0.5) : cfg.sparks,
          this.speedAdjusted(0.46),
          3.1 * cfg.scale,
          6.8,
        );
        return true;
      }

      case "combat-strike": {
        const amount = event.amount ?? 3;
        const isHeavy = amount >= 5;
        const dur = this.speedAdjusted(isHeavy ? 0.4 : 0.32);
        this.spawnArc(
          event.from,
          event.to,
          DEFAULT_COMBAT,
          dur,
          isHeavy ? 2.8 : 2.1,
        );
        this.spawnRing(
          event.to,
          DEFAULT_COMBAT,
          this.speedAdjusted(0.38),
          0.8,
          isHeavy ? 3.8 : 2.9,
          0.82,
          dur * 0.5,
        );
        this.spawnSparks(
          event.to,
          0xffb37a,
          this.fastMode ? 7 : isHeavy ? 20 : 12,
          this.speedAdjusted(0.42),
          isHeavy ? 4.8 : 3.4,
          9.2,
        );
        return true;
      }

      case "stack-resolve": {
        const color = event.colorHex ?? DEFAULT_GOLD;
        this.spawnRing(
          event.at,
          color,
          this.speedAdjusted(0.46),
          3.2,
          0.6,
          0.72,
          0,
          true,
        );
        this.spawnRing(
          event.at,
          0xfff3cf,
          this.speedAdjusted(0.42),
          0.8,
          3.8,
          0.64,
          0.08,
        );
        this.spawnSparks(
          event.at,
          color,
          this.fastMode ? 6 : 14,
          this.speedAdjusted(0.5),
          2.6,
          4.2,
        );
        return true;
      }

      case "counterspell": {
        this.spawnRing(
          event.at,
          DEFAULT_COUNTER,
          this.speedAdjusted(0.42),
          3.8,
          0.55,
          0.86,
          0,
          true,
        );
        this.spawnRing(
          event.at,
          0xd4e8ff,
          this.speedAdjusted(0.36),
          0.7,
          2.8,
          0.68,
          0.06,
        );
        this.spawnSparks(
          event.at,
          DEFAULT_COUNTER,
          this.fastMode ? 8 : 18,
          this.speedAdjusted(0.46),
          4.4,
          7.5,
        );
        return true;
      }

      case "turn-start": {
        this.spawnRing(
          event.at,
          event.colorHex ?? DEFAULT_GOLD,
          this.speedAdjusted(0.62),
          2.2,
          8.5,
          0.34,
          0,
        );
        return true;
      }
    }
  }

  /** Advance active effects by `dt` seconds and recycle finished ones. */
  step(dt: number): void {
    if (this.active.length === 0) return;

    for (let i = this.active.length - 1; i >= 0; i--) {
      const fx = this.active[i]!;
      fx.age += dt;

      if (fx.kind === "ring") {
        if (fx.age < fx.delay) {
          fx.mesh.visible = false;
          continue;
        }
        fx.mesh.visible = true;
        const t = Math.min(1, (fx.age - fx.delay) / fx.duration);
        const eased = 1 - Math.pow(1 - t, 3);
        const scale = THREE.MathUtils.lerp(fx.startScale, fx.endScale, eased);
        fx.mesh.scale.setScalar(scale);
        fx.material.opacity = fx.invert
          ? fx.baseOpacity * Math.sin(t * Math.PI)
          : fx.baseOpacity * (1 - t);
        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      } else if (fx.kind === "arc") {
        const t = Math.min(1, fx.age / fx.duration);
        const pos = this.scratchPos.lerpVectors(fx.from, fx.to, t);
        pos.y = 0.28 + Math.sin(t * Math.PI) * fx.peakY;
        fx.head.position.copy(pos);
        fx.halo.position.copy(pos);
        const fade = t < 0.8 ? 1 : (1 - t) / 0.2;
        fx.headMat.opacity = 0.95 * fade;
        fx.haloMat.opacity = 0.42 * fade;
        fx.trailMat.opacity = 0.72 * fade;

        // Progressive trail sweep
        const attr = fx.trailGeo.getAttribute("position") as THREE.BufferAttribute;
        const tailStart = Math.max(0, t - 0.45);
        for (let s = 0; s <= ARC_SEGMENTS; s++) {
          const u = THREE.MathUtils.lerp(tailStart, t, s / ARC_SEGMENTS);
          const tx = THREE.MathUtils.lerp(fx.from.x, fx.to.x, u);
          const tz = THREE.MathUtils.lerp(fx.from.z, fx.to.z, u);
          const ty = 0.28 + Math.sin(u * Math.PI) * fx.peakY;
          attr.setXYZ(s, tx, ty, tz);
        }
        attr.needsUpdate = true;

        if (t >= 1) {
          this.releaseEffect(fx);
          this.active.splice(i, 1);
        }
      } else {
        const t = Math.min(1, fx.age / fx.duration);
        const attr = fx.geometry.getAttribute("position") as THREE.BufferAttribute;
        const count = fx.count;
        for (let p = 0; p < count; p++) {
          const vx = fx.velocities[p * 3]!;
          const vy = fx.velocities[p * 3 + 1]! - fx.gravity * dt;
          const vz = fx.velocities[p * 3 + 2]!;
          fx.velocities[p * 3 + 1] = vy;
          const nx = attr.getX(p) + vx * dt;
          const ny = Math.max(0.08, attr.getY(p) + vy * dt);
          const nz = attr.getZ(p) + vz * dt;
          attr.setXYZ(p, nx, ny, nz);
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
    if (fx.kind === "ring") {
      fx.mesh.visible = false;
      fx.mesh.removeFromParent();
      if (this.ringPool.length < MAX_POOLED_RINGS) {
        this.ringPool.push(fx);
      } else {
        fx.material.dispose();
      }
    } else if (fx.kind === "arc") {
      fx.head.visible = false;
      fx.halo.visible = false;
      fx.trail.visible = false;
      fx.head.removeFromParent();
      fx.halo.removeFromParent();
      fx.trail.removeFromParent();
      if (this.arcPool.length < MAX_POOLED_ARCS) {
        this.arcPool.push(fx);
      } else {
        fx.headMat.dispose();
        fx.haloMat.dispose();
        fx.trailMat.dispose();
        fx.trailGeo.dispose();
      }
    } else {
      fx.points.visible = false;
      fx.points.removeFromParent();
      if (this.sparkPool.length < MAX_POOLED_SPARKS) {
        this.sparkPool.push(fx);
      } else {
        fx.geometry.dispose();
        fx.material.dispose();
      }
    }
  }

  private destroyEffect(fx: ActiveEffect): void {
    if (fx.kind === "ring") {
      fx.mesh.removeFromParent();
      fx.material.dispose();
    } else if (fx.kind === "arc") {
      fx.head.removeFromParent();
      fx.halo.removeFromParent();
      fx.trail.removeFromParent();
      fx.headMat.dispose();
      fx.haloMat.dispose();
      fx.trailMat.dispose();
      fx.trailGeo.dispose();
    } else {
      fx.points.removeFromParent();
      fx.geometry.dispose();
      fx.material.dispose();
    }
  }

  /** Immediately clear all active transient VFX meshes back to pools. */
  clear(): void {
    for (const fx of this.active) {
      this.releaseEffect(fx);
    }
    this.active.length = 0;
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    for (const fx of this.active) this.destroyEffect(fx);
    this.active.length = 0;
    for (const fx of this.ringPool) this.destroyEffect(fx);
    this.ringPool.length = 0;
    for (const fx of this.arcPool) this.destroyEffect(fx);
    this.arcPool.length = 0;
    for (const fx of this.sparkPool) this.destroyEffect(fx);
    this.sparkPool.length = 0;
    this.ringGeo.dispose();
    this.glowTex?.dispose();
    this.group.removeFromParent();
  }

  private spawnRing(
    at: TablePoint,
    colorHex: number,
    duration: number,
    startScale: number,
    endScale: number,
    baseOpacity: number,
    delay = 0,
    invert = false,
  ): void {
    const pooled = this.ringPool.pop();
    let fx: RingEffect;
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
      fx.invert = invert;
    } else {
      const material = new THREE.MeshBasicMaterial({
        color: colorHex,
        transparent: true,
        opacity: baseOpacity,
        depthWrite: false,
        side: THREE.DoubleSide,
        blending: THREE.AdditiveBlending,
      });
      const mesh = new THREE.Mesh(this.ringGeo, material);
      mesh.renderOrder = 10;
      fx = {
        kind: "ring",
        mesh,
        material,
        age: 0,
        delay,
        duration,
        startScale,
        endScale,
        baseOpacity,
        invert,
      };
    }
    fx.mesh.position.set(at.x, 0.14, at.z);
    fx.mesh.scale.setScalar(startScale);
    fx.mesh.visible = delay <= 0;
    this.group.add(fx.mesh);
    this.active.push(fx);
  }

  private spawnArc(
    from: TablePoint,
    to: TablePoint,
    colorHex: number,
    duration: number,
    peakY: number,
  ): void {
    const pooled = this.arcPool.pop();
    let fx: ArcEffect;
    if (pooled) {
      fx = pooled;
      fx.from.set(from.x, 0.28, from.z);
      fx.to.set(to.x, 0.28, to.z);
      fx.peakY = peakY;
      fx.age = 0;
      fx.duration = duration;
      fx.trailMat.color.setHex(colorHex);
      fx.trailMat.opacity = 0.72;
      fx.headMat.opacity = 0.95;
      fx.haloMat.color.setHex(colorHex);
      fx.haloMat.opacity = 0.42;
      const attr = fx.trailGeo.getAttribute("position") as THREE.BufferAttribute;
      for (let i = 0; i <= ARC_SEGMENTS; i++) {
        attr.setXYZ(i, fx.from.x, fx.from.y, fx.from.z);
      }
      attr.needsUpdate = true;
    } else {
      const start = new THREE.Vector3(from.x, 0.28, from.z);
      const end = new THREE.Vector3(to.x, 0.28, to.z);
      const pts = new Float32Array((ARC_SEGMENTS + 1) * 3);
      for (let i = 0; i <= ARC_SEGMENTS; i++) {
        pts[i * 3] = start.x;
        pts[i * 3 + 1] = start.y;
        pts[i * 3 + 2] = start.z;
      }

      const trailGeo = new THREE.BufferGeometry();
      trailGeo.setAttribute("position", new THREE.BufferAttribute(pts, 3));
      const trailMat = new THREE.LineBasicMaterial({
        color: colorHex,
        transparent: true,
        opacity: 0.72,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      const trail = new THREE.Line(trailGeo, trailMat);
      trail.frustumCulled = false;
      trail.renderOrder = 11;

      const headMat = new THREE.SpriteMaterial({
        color: 0xffffff,
        ...(this.glowTex ? { map: this.glowTex } : {}),
        transparent: true,
        opacity: 0.95,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      const head = new THREE.Sprite(headMat);
      head.scale.set(0.54, 0.54, 1);
      head.renderOrder = 12;

      const haloMat = new THREE.SpriteMaterial({
        color: colorHex,
        ...(this.glowTex ? { map: this.glowTex } : {}),
        transparent: true,
        opacity: 0.42,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
      const halo = new THREE.Sprite(haloMat);
      halo.scale.set(1.08, 1.08, 1);
      halo.renderOrder = 11;

      fx = {
        kind: "arc",
        head,
        headMat,
        halo,
        haloMat,
        trail,
        trailMat,
        trailGeo,
        from: start,
        to: end,
        peakY,
        age: 0,
        duration,
      };
    }

    fx.head.position.copy(fx.from);
    fx.halo.position.copy(fx.from);
    fx.head.visible = true;
    fx.halo.visible = true;
    fx.trail.visible = true;
    this.group.add(fx.trail, fx.halo, fx.head);
    this.active.push(fx);
  }

  private spawnSparks(
    at: TablePoint,
    colorHex: number,
    count: number,
    duration: number,
    speed: number,
    gravity: number,
  ): void {
    const safeCount = Math.max(4, Math.min(MAX_SPARK_COUNT, Math.round(count)));
    const pooled = this.sparkPool.pop();
    let fx: SparkBurstEffect;
    if (pooled) {
      fx = pooled;
      fx.count = safeCount;
      fx.age = 0;
      fx.duration = duration;
      fx.gravity = gravity;
      fx.baseOpacity = 0.9;
      fx.material.color.setHex(colorHex);
      fx.material.opacity = 0.9;
    } else {
      const positions = new Float32Array(MAX_SPARK_COUNT * 3);
      const velocities = new Float32Array(MAX_SPARK_COUNT * 3);
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
      const material = new THREE.PointsMaterial({
        color: colorHex,
        size: 0.26,
        sizeAttenuation: true,
        transparent: true,
        opacity: 0.9,
        depthWrite: false,
        blending: THREE.AdditiveBlending,
      });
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
        duration,
        gravity,
        baseOpacity: 0.9,
      };
    }
    const attr = fx.geometry.getAttribute("position") as THREE.BufferAttribute;
    for (let i = 0; i < safeCount; i++) {
      const angle = (i / safeCount) * Math.PI * 2 + ((i * 7) % 5) * 0.13;
      const radial = speed * (0.45 + ((i * 13) % 10) * 0.07);
      attr.setXYZ(
        i,
        at.x + Math.cos(angle) * 0.25,
        0.22,
        at.z + Math.sin(angle) * 0.25,
      );
      fx.velocities[i * 3] = Math.cos(angle) * radial;
      fx.velocities[i * 3 + 1] = speed * (0.65 + ((i * 17) % 7) * 0.08);
      fx.velocities[i * 3 + 2] = Math.sin(angle) * radial;
    }
    attr.needsUpdate = true;
    fx.geometry.setDrawRange(0, safeCount);
    fx.points.visible = true;
    this.group.add(fx.points);
    this.active.push(fx);
  }
}
