import type { DepartureKind } from "../card-departure";
import type { BoardWipeVariant, ImpactSeam, SceneEffectEvent, TablePoint, VfxImpactTier } from "../vfx";
import type { MovementLifecycleEvent, MovementLifecycleListener } from "./motion-engine";

/**
 * Audio cue emitted by `MovementLifecycleFxCoordinator` in response to
 * authoritative card movement lifecycle hooks (`pickup -> leave -> travel -> impact -> settle`).
 *
 * Keeps `packages/game-scene` 100% decoupled from Web Audio while letting the
 * client audio engine play synchronized, polyphony-capped physical tabletop foley.
 */
export type LifecycleAudioCue =
  | {
      readonly kind: "card-motion";
      readonly action: "flip" | "attach" | "detach" | "control-change" | "merge" | "separate"
        | "reorder" | "withdraw" | "copy-ceased" | "reanimate" | "target";
    }
  | { readonly kind: "dice-roll" | "coin-flip"; readonly settle: number }
  | {
      readonly kind: "draw";
      readonly isViewer: boolean;
      readonly batchIndex: number;
      readonly batchSize: number;
      readonly delaySec: number;
    }
  | {
      readonly kind: "draw-settle";
      readonly batchIndex: number;
      readonly delaySec: number;
    }
  | {
      readonly kind: "play";
      readonly isLand: boolean;
      readonly tier: VfxImpactTier;
      readonly isViewer: boolean;
      readonly batchIndex: number;
      readonly batchSize: number;
    }
  | {
      readonly kind: "tap";
      readonly isMana: boolean;
      readonly quieter: boolean;
      readonly batchIndex: number;
      readonly batchSize: number;
      readonly delaySec: number;
    }
  | {
      readonly kind: "untap";
      readonly quieter: boolean;
      readonly batchIndex: number;
      readonly batchSize: number;
      readonly delaySec: number;
    }
  | {
      readonly kind: "cast-release";
      readonly isViewer: boolean;
    }
  | {
      readonly kind: "spell-cast";
      readonly isAbility: boolean;
      readonly colorHex?: number | undefined;
    }
  | {
      readonly kind: "stack-resolve";
      readonly colorHex?: number | undefined;
    }
  | {
      readonly kind: "counterspell";
    }
  | {
      readonly kind: "attack-declare";
    }
  | {
      readonly kind: "block-declare";
    }
  | {
      readonly kind: "combat-swish";
      readonly power: number;
      readonly index: number;
      readonly delaySec: number;
    }
  | {
      readonly kind: "combat-strike";
      readonly power: number;
      readonly index: number;
      readonly seat: boolean;
      readonly delaySec: number;
    }
  | {
      readonly kind: "combat-return";
    }
  | {
      readonly kind: "departure";
      readonly departureKind: DepartureKind;
      readonly isBoardWipe: boolean;
      readonly variant: BoardWipeVariant;
      readonly tier: VfxImpactTier;
      readonly batchIndex: number;
      readonly batchSize: number;
      readonly accentDelaySec: number;
      readonly speedScale: number;
    }
  | {
      readonly kind: "shuffle";
      readonly delaySec: number;
    }
  | {
      readonly kind: "pile-expand";
      readonly pileKind: string;
    }
  | {
      readonly kind: "pile-collapse";
      readonly pileKind: string;
    }
  | {
      readonly kind: "inspect-enter";
    }
  | {
      readonly kind: "inspect-return";
    };

export type LifecycleAudioListener = (cue: LifecycleAudioCue) => void;

export interface LifecycleVfxSink {
  trigger(event: SceneEffectEvent): boolean;
  impact(seam: ImpactSeam): boolean;
}

export interface LifecycleCameraImpulseSink {
  onCameraImpulse?: ((strength: number, duration: number, delaySec?: number) => void) | undefined;
}

export interface LifecycleFxSource {
  onLifecycle(listener: MovementLifecycleListener): () => void;
}

export interface MovementLifecycleFxOptions {
  /** Optional 3D tabletop VFX sink (e.g. `SceneVfxManager`). */
  vfx?: LifecycleVfxSink | null | undefined;
  /** Optional audio cue listener (or register dynamically via `onAudioCue`). */
  onAudioCue?: LifecycleAudioListener | undefined;
  /** Optional subtle camera thump/impulse sink for heavy impacts & board wipes. */
  cameraImpulse?: LifecycleCameraImpulseSink | undefined;
  /** Resolve a fallback tabletop center when a lifecycle event omits `worldPos`. */
  getTableCenter?: (() => TablePoint) | undefined;
  /** Enable/disable 3D VFX bursts (default `true`). */
  vfxEnabled?: boolean | undefined;
  /** Enable/disable audio cue emission (default `true`). */
  audioEnabled?: boolean | undefined;
  /** Suppress flashes, particles, and camera impulses while keeping crisp motion (default `false`). */
  reducedMotion?: boolean | undefined;
  /** Spike Fast Mode timing compression (default `false`). */
  fastMode?: boolean | undefined;
  /** Monotonic clock in milliseconds (injectable for deterministic tests). */
  nowMs?: (() => number) | undefined;
}

export interface LifecycleFxConfig {
  vfxEnabled?: boolean | undefined;
  audioEnabled?: boolean | undefined;
  reducedMotion?: boolean | undefined;
  fastMode?: boolean | undefined;
}

/** Max coordinated audio voices per simultaneous board-wipe / departure `batchId`. */
export const MAX_BATCH_DEPARTURE_VOICES = 6;
/** Max tabletop VFX blooms per simultaneous board-wipe / departure `batchId`. */
export const MAX_BATCH_DEPARTURE_VFX = 12;
/** Max simultaneous tap/untap audio voices per batch or burst window. */
export const MAX_TAP_POLYPHONY = 3;
/** Max simultaneous draw audio voices per batch or burst window. */
export const MAX_DRAW_POLYPHONY = 3;
/** Max simultaneous permanent enter audio voices per batch. */
export const MAX_ENTER_POLYPHONY = 4;
/** Max simultaneous combat strike audio voices per wave. */
export const MAX_STRIKE_POLYPHONY = 6;

const MAX_TRACKED_BATCHES = 32;
const DEFAULT_CENTER: TablePoint = { x: 0, z: 0 };

type BatchTracker = {
  audioVoices: number;
  vfxCount: number;
  settleVoices: number;
  lastMs: number;
  cameraImpulseFired: boolean;
};

type WindowBurst = {
  windowStartMs: number;
  count: number;
};

function isDepartureReason(reason: string): boolean {
  return (
    reason === "destroy" ||
    reason === "sacrifice" ||
    reason === "exile" ||
    reason === "return-to-hand" ||
    reason === "put-top" ||
    reason === "put-bottom"
  );
}

function resolveDepartureKind(
  reason: string,
  explicit: DepartureKind | undefined,
): DepartureKind {
  if (explicit) return explicit;
  if (reason === "exile") return "burn";
  if (reason === "return-to-hand") return "hand";
  if (reason === "put-top" || reason === "put-bottom") return "library";
  return "rip";
}

function boardWipeVariantFor(kind: DepartureKind): BoardWipeVariant {
  if (kind === "burn") return "exile";
  if (kind === "hand" || kind === "library") return "bounce";
  return "destroy";
}

/**
 * Unified, event-driven Movement Lifecycle VFX & Audio Coordinator.
 *
 * Subscribes exclusively to the shared `MovementLifecycleBus`
 * (`pickup -> leave -> travel -> impact -> settle`) so physical card movement
 * remains 100% independent of whether VFX or sound are enabled.
 *
 * Enforces:
 * - Zero firing on `continuityMode === "replay-seek"` or `"snapshot-reset"`.
 * - Zero VFX bursts/flashes/particles/camera-impulses when `reducedMotion` or `!vfxEnabled`.
 * - Zero audio emission when `!audioEnabled`.
 * - Strict `batchId` staggering, polyphony capping (board wipes <= 6 voices,
 *   multi-land taps <= 3 voices, multi-draws <= 3 voices), and bounded memory
 *   with zero per-frame allocations.
 */
export class MovementLifecycleFxCoordinator {
  private vfx: LifecycleVfxSink | null;
  private readonly cameraImpulse: LifecycleCameraImpulseSink | undefined;
  private readonly getTableCenter: () => TablePoint;
  private readonly nowMs: () => number;
  private readonly audioListeners = new Set<LifecycleAudioListener>();
  private readonly batches = new Map<string, BatchTracker>();
  private readonly cooldowns = new Map<string, number>();
  private readonly bursts = new Map<string, WindowBurst>();
  private readonly impactSeen = new Set<string>();
  private vfxEnabled: boolean;
  private audioEnabled: boolean;
  private reducedMotion: boolean;
  private fastMode: boolean;
  private suppressed = false;
  private unsubscribeSource: (() => void) | null = null;
  private disposed = false;

  constructor(options: MovementLifecycleFxOptions = {}) {
    this.vfx = options.vfx ?? null;
    this.cameraImpulse = options.cameraImpulse;
    this.getTableCenter = options.getTableCenter ?? (() => DEFAULT_CENTER);
    this.nowMs = options.nowMs ?? (() => (typeof performance !== "undefined" ? performance.now() : Date.now()));
    this.vfxEnabled = options.vfxEnabled ?? true;
    this.audioEnabled = options.audioEnabled ?? true;
    this.reducedMotion = options.reducedMotion ?? false;
    this.fastMode = options.fastMode ?? false;
    if (options.onAudioCue) {
      this.audioListeners.add(options.onAudioCue);
    }
  }

  /** Attach directly to a `MovementLifecycleBus` lifecycle source. */
  attach(source: LifecycleFxSource): () => void {
    this.detach();
    const unsub = source.onLifecycle(this.handleEvent);
    this.unsubscribeSource = unsub;
    return () => {
      if (this.unsubscribeSource === unsub) {
        this.detach();
      }
    };
  }

  detach(): void {
    if (this.unsubscribeSource) {
      this.unsubscribeSource();
      this.unsubscribeSource = null;
    }
  }

  configure(config: LifecycleFxConfig): void {
    if (config.vfxEnabled !== undefined) this.vfxEnabled = config.vfxEnabled;
    if (config.audioEnabled !== undefined) this.audioEnabled = config.audioEnabled;
    if (config.reducedMotion !== undefined) this.reducedMotion = config.reducedMotion;
    if (config.fastMode !== undefined) this.fastMode = config.fastMode;
  }

  /**
   * Temporarily suppress all FX during initial match hydration, `replay-seek`,
   * or `snapshot-reset` reconciliation.
   */
  setSuppressed(suppressed: boolean): void {
    this.suppressed = suppressed;
    if (suppressed) {
      this.resetTracking();
    }
  }

  onAudioCue(listener: LifecycleAudioListener): () => void {
    this.audioListeners.add(listener);
    return () => {
      this.audioListeners.delete(listener);
    };
  }

  resetTracking(): void {
    this.batches.clear();
    this.cooldowns.clear();
    this.bursts.clear();
    this.impactSeen.clear();
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.detach();
    this.audioListeners.clear();
    this.resetTracking();
    this.vfx = null;
  }

  private get canTriggerVfx(): boolean {
    return !this.disposed && !this.suppressed && this.vfx !== null && this.vfxEnabled && !this.reducedMotion;
  }

  private get canEmitAudio(): boolean {
    return !this.disposed && !this.suppressed && this.audioEnabled && this.audioListeners.size > 0;
  }

  tabletopToss(kind: "dice-roll" | "coin-flip", settle: number): void {
    this.emitAudio({ kind, settle });
  }

  private cardMotion(action: Extract<LifecycleAudioCue, { kind: "card-motion" }>["action"], now: number): void {
    // One gesture for a group of simultaneous reveals, attachments or moves.
    if (this.allowCooldown(action, 100, now)) this.emitAudio({ kind: "card-motion", action });
  }

  playCardInteraction(action: "target" | "reorder" | "mana"): void {
    if (action === "mana") {
      this.emitAudio({ kind: "tap", isMana: true, quieter: false, batchIndex: 0, batchSize: 1, delaySec: 0 });
      return;
    }
    this.cardMotion(action, this.nowMs());
  }

  private emitAudio(cue: LifecycleAudioCue): void {
    if (!this.canEmitAudio) return;
    for (const listener of this.audioListeners) {
      try {
        listener(cue);
      } catch {
        // Never allow an audio listener failure to disrupt card motion or VFX.
      }
    }
  }

  private triggerVfx(event: SceneEffectEvent): void {
    if (!this.canTriggerVfx || !this.vfx) return;
    this.vfx.trigger(event);
  }

  private triggerImpactSeam(seam: ImpactSeam): void {
    if (!this.canTriggerVfx || !this.vfx) return;
    this.vfx.impact(seam);
  }

  private triggerImpulse(strength: number, duration: number, delaySec = 0): void {
    if (!this.canTriggerVfx || !this.cameraImpulse?.onCameraImpulse) return;
    this.cameraImpulse.onCameraImpulse(strength, duration, delaySec);
  }

  private getOrCreateBatch(key: string, now: number): BatchTracker {
    const existing = this.batches.get(key);
    if (existing) {
      existing.lastMs = now;
      return existing;
    }
    if (this.batches.size >= MAX_TRACKED_BATCHES) {
      const oldestKey = this.batches.keys().next().value;
      if (oldestKey !== undefined) this.batches.delete(oldestKey);
    }
    const created: BatchTracker = {
      audioVoices: 0,
      vfxCount: 0,
      settleVoices: 0,
      lastMs: now,
      cameraImpulseFired: false,
    };
    this.batches.set(key, created);
    return created;
  }

  private allowCooldown(key: string, cooldownMs: number, now: number): boolean {
    const prev = this.cooldowns.get(key);
    if (prev !== undefined && now - prev < cooldownMs) return false;
    if (this.cooldowns.size >= MAX_TRACKED_BATCHES) {
      const oldestKey = this.cooldowns.keys().next().value;
      if (oldestKey !== undefined) this.cooldowns.delete(oldestKey);
    }
    this.cooldowns.set(key, now);
    return true;
  }

  /**
   * Claim a slot inside a rolling burst window (e.g. tapping 5+ lands in quick
   * succession even if each tap arrives in a separate event or staged click).
   * Returns the 0-based voice index if admitted, or `-1` when capped.
   */
  private claimBurstSlot(key: string, windowMs: number, maxCount: number, now: number): number {
    const existing = this.bursts.get(key);
    if (!existing || now - existing.windowStartMs > windowMs) {
      if (this.bursts.size >= MAX_TRACKED_BATCHES) {
        const oldestKey = this.bursts.keys().next().value;
        if (oldestKey !== undefined) this.bursts.delete(oldestKey);
      }
      this.bursts.set(key, { windowStartMs: now, count: 1 });
      return 0;
    }
    if (existing.count >= maxCount) return -1;
    const idx = existing.count;
    existing.count += 1;
    return idx;
  }

  private recordImpactKey(event: MovementLifecycleEvent): string {
    return `${event.batchId ?? ""}:${event.actorInstanceId}:${event.reason}`;
  }

  private rememberImpact(key: string): void {
    if (this.impactSeen.size >= MAX_TRACKED_BATCHES * 2) {
      const oldest = this.impactSeen.values().next().value;
      if (oldest !== undefined) this.impactSeen.delete(oldest);
    }
    this.impactSeen.add(key);
  }

  readonly handleEvent: MovementLifecycleListener = (event: MovementLifecycleEvent): void => {
    if (this.disposed || this.suppressed) return;
    const meta = event.meta;
    // Strict Replay-Seek & Snapshot-Reset guard: NEVER fire VFX or SFX!
    if (meta?.continuityMode === "replay-seek" || meta?.continuityMode === "snapshot-reset") {
      return;
    }

    const now = this.nowMs();
    // A generic zone change can still be a concrete tear, burn or return.
    const reason = event.reason;
    const departure = isDepartureReason(reason) || (reason === "zone-change" && !!meta?.departureKind);
    const phase = event.phase;
    const batchId = event.batchId;

    if (phase === "leave") {
      switch (reason) {
        case "transform":
        case "turn-face-up":
        case "turn-face-down":
        case "reveal":
        case "conceal":
        case "inspect-flip":
          return this.cardMotion("flip", now);
        case "attach":
        case "detach":
        case "control-change":
        case "merge":
        case "separate":
        case "reorder":
          return this.cardMotion(reason, now);
        case "reanimate":
          this.cardMotion("reanimate", now);
          break;
      }
    }

    // A world-space destination can also be a pile or a hidden hand.
    // A search only sounds as its individual, visible steps take place.
    if (!departure && (reason === "zone-change" || reason === "search") &&
        !(event.toSpace === "world" && (meta?.isPermanent || meta?.isLand))) {
      if (phase === "leave") this.cardMotion("withdraw", now);
      return;
    }

    // 1. Draw (`draw`): sleeve slide on `leave`, soft physical arrival tap on `settle`.
    if (reason === "draw") {
      const isViewer = meta?.isViewer ?? event.toSpace === "camera";
      if (phase === "leave") {
        const batchKey = batchId ? `draw:${batchId}` : "";
        if (batchKey) {
          const tracker = this.getOrCreateBatch(batchKey, now);
          if (tracker.audioVoices >= MAX_DRAW_POLYPHONY) return;
          const idx = tracker.audioVoices;
          tracker.audioVoices += 1;
          this.emitAudio({
            kind: "draw",
            isViewer,
            batchIndex: idx,
            batchSize: Math.max(meta?.batchSize ?? 1, idx + 1),
            delaySec: 0,
          });
        } else {
          const slot = this.claimBurstSlot("draw", 220, MAX_DRAW_POLYPHONY, now);
          if (slot < 0) return;
          this.emitAudio({
            kind: "draw",
            isViewer,
            batchIndex: slot,
            batchSize: Math.max(meta?.batchSize ?? 1, slot + 1),
            delaySec: slot * 0.045,
          });
        }
      } else if (phase === "settle" && isViewer) {
        const batchKey = batchId ? `draw:${batchId}` : "";
        if (batchKey) {
          const tracker = this.getOrCreateBatch(batchKey, now);
          if (tracker.settleVoices >= 2) return;
          const idx = tracker.settleVoices;
          tracker.settleVoices += 1;
          this.emitAudio({ kind: "draw-settle", batchIndex: idx, delaySec: 0 });
        } else if (this.allowCooldown("draw-settle", 120, now)) {
          this.emitAudio({ kind: "draw-settle", batchIndex: 0, delaySec: 0 });
        }
      }
      return;
    }

    // 2. Opening Deal & Mulligans (`opening-deal`, `mulligan-draw`, `mulligan-return`, `opening-keep`)
    if (reason === "opening-deal" || reason === "mulligan-draw") {
      if (phase === "pickup") {
        const batchKey = `opening:${batchId ?? "deal"}`;
        const tracker = this.getOrCreateBatch(batchKey, now);
        if (tracker.audioVoices >= MAX_DRAW_POLYPHONY) return;
        const idx = tracker.audioVoices;
        tracker.audioVoices += 1;
        this.emitAudio({
          kind: "draw",
          isViewer: true,
          batchIndex: idx,
          batchSize: Math.max(meta?.batchSize ?? 7, idx + 1),
          delaySec: idx * (this.fastMode ? 0.055 : 0.088),
        });
      }
      return;
    }
    if (reason === "mulligan-return" || reason === "opening-keep") {
      if (phase === "leave") {
        const key = `${reason}:${batchId ?? "opening"}`;
        if (this.allowCooldown(key, 260, now)) {
          this.emitAudio({ kind: "pile-collapse", pileKind: "hand" });
        }
      }
      return;
    }

    // 3. Shuffle (`shuffle`): restrained tactile physical riffle sound.
    if (reason === "shuffle") {
      if (phase === "pickup" || phase === "leave") {
        if (this.allowCooldown("shuffle", 460, now)) {
          this.emitAudio({ kind: "shuffle", delaySec: Math.max(0, meta?.accentDelaySec ?? 0) });
        }
      }
      return;
    }

    // 4. Tap / Untap (`tap`, `untap`): crisp short pivot sound + subtle mana glow + polyphony cap.
    if (reason === "tap" || reason === "untap") {
      if (phase === "leave") {
        const isTap = reason === "tap";
        const isViewer = meta?.isViewer ?? true;
        const isMana = isTap && Boolean(meta?.isLand ?? true);
        const batchKey = batchId ? `${reason}:${batchId}` : "";
        let voiceIdx: number;
        if (batchKey) {
          const tracker = this.getOrCreateBatch(batchKey, now);
          if (isMana && meta?.worldPos && tracker.vfxCount < MAX_TAP_POLYPHONY) {
            tracker.vfxCount += 1;
            this.triggerVfx({
              kind: "mana-tap",
              at: meta.worldPos,
              colorHex: meta.colorHex,
            });
          }
          if (tracker.audioVoices >= MAX_TAP_POLYPHONY) return;
          voiceIdx = tracker.audioVoices;
          tracker.audioVoices += 1;
        } else {
          voiceIdx = this.claimBurstSlot(reason, 180, MAX_TAP_POLYPHONY, now);
          if (isMana && meta?.worldPos && voiceIdx >= 0) {
            this.triggerVfx({
              kind: "mana-tap",
              at: meta.worldPos,
              colorHex: meta.colorHex,
            });
          }
          if (voiceIdx < 0) return;
        }
        const batchSize = Math.max(meta?.batchSize ?? 1, voiceIdx + 1);
        const staggerSec = voiceIdx > 0 ? voiceIdx * (this.fastMode ? 0.022 : 0.036) : 0;
        if (isTap) {
          this.emitAudio({
            kind: "tap",
            isMana,
            quieter: !isViewer,
            batchIndex: voiceIdx,
            batchSize,
            delaySec: staggerSec,
          });
        } else {
          this.emitAudio({
            kind: "untap",
            quieter: !isViewer,
            batchIndex: voiceIdx,
            batchSize,
            delaySec: staggerSec,
          });
        }
      }
      return;
    }

    // 5. Cast (`cast-announce`, `cast-commit`): physical release cue + restrained color-attuned stack commit.
    if (reason === "cast-announce") {
      if (phase === "leave") {
        if (this.allowCooldown(`cast-announce:${event.visualId}`, 140, now)) {
          this.emitAudio({
            kind: "cast-release",
            isViewer: meta?.isViewer ?? true,
          });
        }
      }
      return;
    }
    if (reason === "cast-commit" || reason === "spell-copy-created") {
      if (phase === "impact") {
        const isAbility = Boolean(meta?.isAbility) || reason === "spell-copy-created";
        const to = meta?.worldPos ?? this.getTableCenter();
        const from = meta?.originPos;
        if (from && Math.hypot(to.x - from.x, to.z - from.z) > 0.25) {
          this.triggerVfx({
            kind: "spell-cast",
            from,
            to,
            colorHex: meta?.colorHex,
            impactTier: isAbility ? "subtle" : (meta?.impactTier ?? "standard"),
          });
        } else {
          this.triggerVfx({
            kind: "stack-resolve",
            at: to,
            colorHex: meta?.colorHex,
          });
        }
        if (this.allowCooldown("spell-cast", 90, now)) {
          this.emitAudio({
            kind: "spell-cast",
            isAbility,
            colorHex: meta?.colorHex,
          });
        }
      }
      return;
    }

    // 6. Play Land & Permanent Enter (`resolve-permanent`, `reanimate`, `token-created`, `zone-change` to battlefield)
    if (
      (reason === "resolve-permanent" ||
        reason === "reanimate" ||
        reason === "token-created" ||
        reason === "search" ||
        (reason === "zone-change" && !departure)) &&
      event.toSpace === "world"
    ) {
      // Only an actual permanent resolution sounds on stack exit. All entries
      // share the separate tabletop contact at impact.
      if (reason === "resolve-permanent" && phase === "leave" && this.allowCooldown("stack-resolve", 110, now)) {
        this.emitAudio({ kind: "stack-resolve", colorHex: meta?.colorHex });
      }
      const impactKey = this.recordImpactKey(event);
      if (phase === "impact") {
        this.rememberImpact(impactKey);
        this.handlePermanentPlacement(event, now);
      } else if (phase === "settle" && !this.impactSeen.delete(impactKey)) {
        this.handlePermanentPlacement(event, now);
      }
      return;
    }

    // 7. Spell Resolve (`resolve-spell`), Counter (`counter`), Copy Cease (`copy-ceased`)
    if (reason === "resolve-spell") {
      const impactKey = this.recordImpactKey(event);
      if (phase === "impact") {
        this.rememberImpact(impactKey);
        this.triggerVfx({
          kind: "stack-resolve",
          at: meta?.worldPos ?? this.getTableCenter(),
          colorHex: meta?.colorHex,
        });
        if (this.allowCooldown("stack-resolve", 110, now)) {
          this.emitAudio({ kind: "stack-resolve", colorHex: meta?.colorHex });
        }
      } else if (phase === "settle" && !this.impactSeen.delete(impactKey)) {
        this.triggerVfx({
          kind: "stack-resolve",
          at: meta?.worldPos ?? this.getTableCenter(),
          colorHex: meta?.colorHex,
        });
        if (this.allowCooldown("stack-resolve", 110, now)) {
          this.emitAudio({ kind: "stack-resolve", colorHex: meta?.colorHex });
        }
      }
      return;
    }

    if (reason === "counter") {
      const impactKey = this.recordImpactKey(event);
      if (phase === "impact" || (phase === "settle" && !this.impactSeen.delete(impactKey))) {
        if (phase === "impact") this.rememberImpact(impactKey);
        const at = meta?.worldPos ?? this.getTableCenter();
        this.triggerVfx({ kind: "counterspell", at });
        this.triggerImpulse(0.12, 0.2);
        if (this.allowCooldown("counterspell", 140, now)) {
          this.emitAudio({ kind: "counterspell" });
        }
      }
      return;
    }

    if (reason === "copy-ceased") {
      if (phase === "impact") this.cardMotion("copy-ceased", now);
      if (phase === "impact" && meta?.worldPos) {
        this.triggerVfx({
          kind: "card-bounce",
          at: meta.worldPos,
        });
      }
      return;
    }

    // 8. Combat (`declare-attacker`, `declare-blocker`, `combat-strike`, `combat-damage`, `remove-from-combat`, `combat-return`)
    if (reason === "declare-attacker") {
      if (phase === "pickup" && this.allowCooldown("attack-declare", 160, now)) {
        this.emitAudio({ kind: "attack-declare" });
      }
      return;
    }

    if (reason === "declare-blocker") {
      if (phase === "pickup" && this.allowCooldown("block-declare", 160, now)) {
        this.emitAudio({ kind: "block-declare" });
      }
      return;
    }

    if (reason === "combat-strike") {
      const power = Math.max(1, meta?.power ?? 2);
      const index = Math.max(0, meta?.batchIndex ?? 0);
      if (phase === "leave") {
        if (index < MAX_STRIKE_POLYPHONY && meta?.accentDelaySec !== undefined) {
          this.emitAudio({
            kind: "combat-swish",
            power,
            index,
            delaySec: Math.max(0, meta.accentDelaySec),
          });
        }
      } else if (phase === "impact") {
        if (meta?.impactSeam) {
          this.triggerImpactSeam(meta.impactSeam);
        } else if (meta?.worldPos) {
          this.triggerVfx({
            kind: "combat-strike",
            from: meta.originPos ?? this.getTableCenter(),
            to: meta.worldPos,
            amount: power,
          });
        }
        if (index < MAX_STRIKE_POLYPHONY) {
          this.emitAudio({
            kind: "combat-strike",
            power,
            index,
            seat: Boolean(meta?.targetIsSeat),
            delaySec: 0,
          });
        }
      }
      return;
    }

    if (reason === "combat-return" || reason === "remove-from-combat") {
      if (phase === "settle" && this.allowCooldown("combat-return", 180, now)) {
        this.emitAudio({ kind: "combat-return" });
      }
      return;
    }

    // 9. Destroy / Sacrifice / Exile / Bounce / Tuck & Coordinated Board Wipes (`batchId`)
    if (departure) {
      if (phase === "leave") {
        const depKind = resolveDepartureKind(reason, meta?.departureKind);
        const variant = boardWipeVariantFor(depKind);
        const batchKey = batchId ? `dep:${batchId}` : `dep:single:${event.actorInstanceId}`;
        const tracker = this.getOrCreateBatch(batchKey, now);
        const declaredBatchSize = Math.max(meta?.batchSize ?? 1, tracker.audioVoices + 1);
        const isBoardWipe = declaredBatchSize >= 3;
        const tier: VfxImpactTier = meta?.impactTier ?? "standard";

        // Restrained localized tabletop glow beneath the departing/burning/ripping card mesh.
        if (meta?.worldPos && tracker.vfxCount < MAX_BATCH_DEPARTURE_VFX) {
          tracker.vfxCount += 1;
          if (depKind === "rip") {
            this.triggerVfx({
              kind: "card-destroy",
              at: meta.worldPos,
              colorHex: meta.colorHex,
              impactTier: isBoardWipe ? "standard" : tier,
            });
          } else if (depKind === "burn") {
            this.triggerVfx({
              kind: "card-exile",
              at: meta.worldPos,
              impactTier: isBoardWipe ? "standard" : tier,
            });
          } else if (depKind === "hand") {
            this.triggerVfx({
              kind: "card-bounce",
              at: meta.worldPos,
            });
          }
        }

        // Restrained camera thump once per board wipe or heavy/epic destruction.
        if (!tracker.cameraImpulseFired) {
          if (isBoardWipe) {
            tracker.cameraImpulseFired = true;
            this.triggerImpulse(variant === "bounce" ? 0.2 : 0.3, 0.36);
          } else if (depKind === "rip" && (tier === "heavy" || tier === "epic")) {
            tracker.cameraImpulseFired = true;
            this.triggerImpulse(tier === "epic" ? 0.2 : 0.12, 0.2);
          }
        }

        // Polyphony-capped staggered departure audio (<= 6 voices per batchId).
        // Always assign `voiceIdx` (0..5) so out-of-order departure fire never
        // drops voices in downstream polyphony caps.
        if (tracker.audioVoices < MAX_BATCH_DEPARTURE_VOICES) {
          const voiceIdx = tracker.audioVoices;
          tracker.audioVoices += 1;
          this.emitAudio({
            kind: "departure",
            departureKind: depKind,
            isBoardWipe,
            variant,
            tier,
            batchIndex: voiceIdx,
            batchSize: declaredBatchSize,
            accentDelaySec: Math.max(0, meta?.accentDelaySec ?? 0),
            speedScale: meta?.speedScale ?? (this.fastMode ? 0.55 : 1),
          });
        }
      }
      return;
    }

    // Discard & Mill: quiet physical card glide without heavy destruction audio.
    if (reason === "discard" || reason === "mill") {
      if (phase === "leave") {
        const batchKey = batchId ? `disc:${batchId}` : "";
        const slot = batchKey
          ? (() => {
              const t = this.getOrCreateBatch(batchKey, now);
              if (t.audioVoices >= MAX_DRAW_POLYPHONY) return -1;
              return t.audioVoices++;
            })()
          : this.claimBurstSlot(reason, 200, MAX_DRAW_POLYPHONY, now);
        if (slot < 0) return;
        this.emitAudio({
          kind: "draw",
          isViewer: false,
          batchIndex: slot,
          batchSize: Math.max(meta?.batchSize ?? 1, slot + 1),
          delaySec: 0,
        });
      }
      return;
    }

    // 10. Pile Expand/Collapse & Physical Inspection
    if (reason === "pile-expand") {
      if (phase === "leave" && this.allowCooldown("pile-expand", 180, now)) {
        this.emitAudio({ kind: "pile-expand", pileKind: meta?.pileKind ?? "graveyard" });
      }
      return;
    }

    if (reason === "pile-collapse" || reason === "decision-return") {
      if (phase === "leave" && this.allowCooldown("pile-collapse", 180, now)) {
        this.emitAudio({ kind: "pile-collapse", pileKind: meta?.pileKind ?? "graveyard" });
      }
      return;
    }

    if (reason === "inspect-enter") {
      if (phase === "pickup" && this.allowCooldown("inspect-enter", 140, now)) {
        this.emitAudio({ kind: "inspect-enter" });
      }
      return;
    }

    if (reason === "inspect-return") {
      if (phase === "leave" && this.allowCooldown("inspect-return", 140, now)) {
        this.emitAudio({ kind: "inspect-return" });
      }
      return;
    }
  };

  private handlePermanentPlacement(event: MovementLifecycleEvent, now: number): void {
    const meta = event.meta;
    const isLand = Boolean(meta?.isLand);
    const tier: VfxImpactTier = isLand ? "subtle" : (meta?.impactTier ?? "standard");
    const batchId = event.batchId;
    const batchKey = batchId ? `enter:${batchId}` : "";
    let voiceIdx = 0;
    let batchSize = meta?.batchSize ?? 1;

    if (batchKey) {
      const tracker = this.getOrCreateBatch(batchKey, now);
      if (meta?.worldPos && tracker.vfxCount < MAX_BATCH_DEPARTURE_VFX) {
        tracker.vfxCount += 1;
        this.triggerVfx({
          kind: "card-play",
          at: meta.worldPos,
          colorHex: meta.colorHex,
          impactTier: tier,
        });
      }
      if (!isLand && !tracker.cameraImpulseFired && (tier === "heavy" || tier === "epic")) {
        tracker.cameraImpulseFired = true;
        this.triggerImpulse(tier === "epic" ? 0.2 : 0.12, 0.22);
      }
      if (tracker.audioVoices >= MAX_ENTER_POLYPHONY) return;
      voiceIdx = tracker.audioVoices;
      tracker.audioVoices += 1;
      batchSize = Math.max(batchSize, voiceIdx + 1);
    } else {
      if (meta?.worldPos) {
        this.triggerVfx({
          kind: "card-play",
          at: meta.worldPos,
          colorHex: meta.colorHex,
          impactTier: tier,
        });
      }
      if (!isLand && (tier === "heavy" || tier === "epic")) {
        this.triggerImpulse(tier === "epic" ? 0.2 : 0.12, 0.22);
      }
      voiceIdx = this.claimBurstSlot("enter", 160, MAX_ENTER_POLYPHONY, now);
      if (voiceIdx < 0) return;
      batchSize = Math.max(batchSize, voiceIdx + 1);
    }

    this.emitAudio({
      kind: "play",
      isLand,
      tier,
      isViewer: meta?.isViewer ?? true,
      batchIndex: voiceIdx,
      batchSize,
    });
  }
}
