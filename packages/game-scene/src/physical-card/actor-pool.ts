import type * as THREE from "three";

/**
 * Stable viewer-safe presentation identity shared by one physical card across
 * opaque server handle rotations (`H1 -> H2 -> H3`).
 */
export type VisualCardId = string;

/** Active face orientation for double-faced cards. */
export type CardActiveFace = "front" | "back";

/**
 * Minimum contract required for a 3D card actor managed by `CardActorPool`.
 */
export interface PoolableCardActor {
  readonly surfaceId: string;
  readonly group: THREE.Group;
}

export interface CardActorPoolOptions<TActor extends PoolableCardActor> {
  /** Maximum number of idle actors retained across all surface buckets (default 48). */
  readonly maxPoolSize?: number | undefined;
  /** Optional surface bucket key resolver (defaults to `actor.surfaceId`). */
  readonly getSurfaceKey?: ((actor: TActor) => string) | undefined;
  /**
   * Cleanly scrub an actor before placing it in the pool: detach from scene graph,
   * hide, release active foil leases, clear per-card textures/overlays, and zero
   * velocities/transient state while preserving reusable geometry & primary materials.
   */
  readonly resetForPool: (actor: TActor) => void;
  /** Permanently destroy an actor and release all GPU materials/buffers it owns. */
  readonly disposeActor: (actor: TActor) => void;
}

export interface CardActorPoolMetrics {
  readonly pooledCount: number;
  readonly poolReuses: number;
  readonly actorsCreated: number;
  readonly actorsDisposed: number;
  readonly evictions: number;
  readonly maxPoolSize: number;
  readonly surfaceBucketCount: number;
}

/**
 * Bounded, surface-bucketed 3D CardActor pool used directly by `live-match-scene.ts`.
 *
 * Reuses `THREE.Group` hierarchies, shared sleeve/card geometries, and reusable
 * primary face materials across hand, battlefield, piles, casting, stack,
 * opening hand, decision trays, and transient zone-travel actors while enforcing
 * deterministic full disposal on eviction, cosmetics invalidation, and teardown.
 */
export class CardActorPool<TActor extends PoolableCardActor> {
  private readonly maxPoolSize: number;
  private readonly getSurfaceKeyFn: (actor: TActor) => string;
  private readonly resetForPoolFn: (actor: TActor) => void;
  private readonly disposeActorFn: (actor: TActor) => void;

  private readonly buckets = new Map<string, TActor[]>();
  private readonly pooledSet = new Set<TActor>();
  private readonly lruOrder: TActor[] = [];

  private disposed = false;
  private poolReuses = 0;
  private actorsCreated = 0;
  private actorsDisposed = 0;
  private evictions = 0;

  constructor(options: CardActorPoolOptions<TActor>) {
    this.maxPoolSize = Math.max(0, Math.floor(options.maxPoolSize ?? 48));
    this.getSurfaceKeyFn = options.getSurfaceKey ?? ((actor) => actor.surfaceId);
    this.resetForPoolFn = options.resetForPool;
    this.disposeActorFn = options.disposeActor;
  }

  /** Number of idle actors currently held in the pool. */
  get pooledCount(): number {
    return this.pooledSet.size;
  }

  /** True once `dispose()` has been called. */
  get isDisposed(): boolean {
    return this.disposed;
  }

  /**
   * Acquire a ready actor for `surfaceId`, reusing a pooled actor if one is
   * available or allocating a new actor via `create()` otherwise.
   */
  acquire(
    surfaceId: string,
    create: () => TActor,
    onReuse?: (actor: TActor) => void,
  ): TActor {
    const bucket = this.buckets.get(surfaceId);
    if (bucket && bucket.length > 0) {
      const actor = bucket.pop()!;
      if (bucket.length === 0) {
        this.buckets.delete(surfaceId);
      }
      this.pooledSet.delete(actor);
      const lruIdx = this.lruOrder.indexOf(actor);
      if (lruIdx >= 0) {
        this.lruOrder.splice(lruIdx, 1);
      }
      this.poolReuses += 1;
      onReuse?.(actor);
      return actor;
    }

    const fresh = create();
    this.actorsCreated += 1;
    return fresh;
  }

  /**
   * Return an actor to the pool for future reuse, or dispose it immediately if
   * the pool is disposed or configured with `maxPoolSize === 0`.
   *
   * Returns `true` if the actor was retained in the pool, `false` if it was
   * disposed or ignored as a duplicate release.
   */
  release(actor: TActor): boolean {
    if (this.pooledSet.has(actor)) {
      return false;
    }

    if (this.disposed || this.maxPoolSize <= 0) {
      this.destroyActor(actor);
      return false;
    }

    this.resetForPoolFn(actor);

    while (this.pooledSet.size >= this.maxPoolSize && this.lruOrder.length > 0) {
      const oldest = this.lruOrder.shift()!;
      this.removeFromBucket(oldest);
      this.pooledSet.delete(oldest);
      this.evictions += 1;
      this.destroyActor(oldest);
    }

    const bucketKey = this.getSurfaceKeyFn(actor);
    let bucket = this.buckets.get(bucketKey);
    if (!bucket) {
      bucket = [];
      this.buckets.set(bucketKey, bucket);
    }
    bucket.push(actor);
    this.pooledSet.add(actor);
    this.lruOrder.push(actor);
    return true;
  }

  /**
   * Dispose all pooled actors belonging to a specific surface bucket (e.g. when
   * a seat swaps sleeves or card-back cosmetics).
   */
  evictSurface(surfaceId: string): number {
    const bucket = this.buckets.get(surfaceId);
    if (!bucket || bucket.length === 0) return 0;
    this.buckets.delete(surfaceId);
    let count = 0;
    for (const actor of bucket) {
      if (!this.pooledSet.delete(actor)) continue;
      const idx = this.lruOrder.indexOf(actor);
      if (idx >= 0) this.lruOrder.splice(idx, 1);
      this.destroyActor(actor);
      count += 1;
    }
    return count;
  }

  /**
   * Deterministically dispose all currently pooled actors while keeping the
   * pool open for subsequent allocations (e.g. after global cosmetics reload).
   */
  clear(): number {
    let count = 0;
    while (this.lruOrder.length > 0) {
      const actor = this.lruOrder.shift()!;
      this.pooledSet.delete(actor);
      this.destroyActor(actor);
      count += 1;
    }
    this.buckets.clear();
    this.pooledSet.clear();
    return count;
  }

  /**
   * Permanently dispose all pooled actors and close the pool so any further
   * `release()` calls immediately destroy their actors.
   */
  dispose(): number {
    this.disposed = true;
    return this.clear();
  }

  /** Snapshot current pool sizing and lifecycle counters. */
  getMetrics(): CardActorPoolMetrics {
    return {
      pooledCount: this.pooledSet.size,
      poolReuses: this.poolReuses,
      actorsCreated: this.actorsCreated,
      actorsDisposed: this.actorsDisposed,
      evictions: this.evictions,
      maxPoolSize: this.maxPoolSize,
      surfaceBucketCount: this.buckets.size,
    };
  }

  /** Reset cumulative diagnostic counters without disturbing currently pooled actors. */
  resetCounters(): void {
    this.poolReuses = 0;
    this.actorsCreated = 0;
    this.actorsDisposed = 0;
    this.evictions = 0;
  }

  private removeFromBucket(actor: TActor): void {
    const bucketKey = this.getSurfaceKeyFn(actor);
    const bucket = this.buckets.get(bucketKey);
    if (!bucket) return;
    const idx = bucket.indexOf(actor);
    if (idx >= 0) {
      bucket.splice(idx, 1);
    }
    if (bucket.length === 0) {
      this.buckets.delete(bucketKey);
    }
  }

  private destroyActor(actor: TActor): void {
    this.actorsDisposed += 1;
    this.disposeActorFn(actor);
  }
}
