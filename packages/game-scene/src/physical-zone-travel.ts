import type {
  CardCoordinateSpace,
  MovementLifecycleEvent,
  MovementLifecycleListener,
  MovementLifecycleMetadata,
  MovementLifecyclePhase,
  MovementLifecycleVelocitySnapshot,
} from "./physical-card";

export type LiveMovementContinuityMode =
  | "forward"
  | "snapshot-reset"
  | "replay-seek";

export type LiveMovementZone =
  | "library"
  | "hand"
  | "battlefield"
  | "graveyard"
  | "stack"
  | "exile"
  | "command"
  | "sideboard"
  | "outside";

export type LiveMovementEndpoint = {
  readonly handle?: string | undefined;
  readonly stackHandle?: string | undefined;
  readonly visualId: string | null;
  readonly zone: LiveMovementZone;
  readonly ownerSeatId: string;
  readonly controllerSeatId?: string | undefined;
  readonly visibility: "known" | "anonymous";
  readonly positionHint?: "top" | "bottom" | "unknown" | undefined;
  readonly count?: number | undefined;
};

export type LiveMovementEvent = {
  readonly eventSequence: string;
  readonly batchId: string;
  readonly category: string;
  readonly reason: string;
  readonly breaksContinuity: boolean;
  readonly sources: readonly LiveMovementEndpoint[];
  readonly destinations: readonly LiveMovementEndpoint[];
};

export type LiveMovementFrame = {
  readonly continuityMode: LiveMovementContinuityMode;
  readonly fromEventSequence: string;
  readonly toEventSequence: string;
  readonly events: readonly LiveMovementEvent[];
};

export type LiveCombatAttackerEntry = {
  readonly attacker: string;
  readonly targetSeatId?: string | undefined;
  readonly targetObjectHandle?: string | undefined;
  readonly declared: boolean;
};

export type LiveCombatBlockerEntry = {
  readonly blocker: string;
  readonly attacker: string;
  readonly declared: boolean;
};

export type LiveCombatState = {
  readonly attackers: readonly LiveCombatAttackerEntry[];
  readonly blockers: readonly LiveCombatBlockerEntry[];
};

export type PlannedZoneJourneyKind =
  | "actor-transfer"
  | "pile-arrival"
  | "pile-departure"
  | "transient-travel"
  | "token-spawn"
  | "copy-cease"
  | "split-spawn"
  | "merge-consume"
  | "library-shuffle"
  | "combat-event";

export type PlannedZoneJourney = {
  readonly kind: PlannedZoneJourneyKind;
  readonly eventSequence: string;
  readonly batchId: string;
  readonly batchIndex: number;
  readonly batchSize: number;
  readonly delaySec: number;
  readonly category: string;
  readonly reason: string;
  readonly breaksContinuity: boolean;
  readonly source: LiveMovementEndpoint | null;
  readonly destination: LiveMovementEndpoint | null;
  /** True when the originating 3D actor should be reclaimed/kept alive into destination. */
  readonly preserveActor: boolean;
  /** True when the traveling card should flip face-down before settling (e.g. tuck to library). */
  readonly flipFaceDown: boolean;
  /** True when the traveling card should flip face-up during arrival (e.g. draw/mill/search). */
  readonly flipFaceUp: boolean;
};

export type PlannedMovementFrame = {
  readonly mode: LiveMovementContinuityMode;
  readonly resetImmediate: boolean;
  readonly fromEventSequence: string;
  readonly toEventSequence: string;
  readonly journeys: readonly PlannedZoneJourney[];
};

const MAX_BATCH_STAGGER_SPAN_SEC = 0.28;
const DRAW_STAGGER_STEP_SEC = 0.068;
const DEFAULT_STAGGER_STEP_SEC = 0.052;

/**
 * Compute deterministic stagger delay (seconds) for simultaneous movements
 * sharing a `batchId` (board wipes, mass reanimation, simultaneous draws).
 */
export function computeBatchStaggerSec(
  batchIndex: number,
  batchSize: number,
  reason: string,
): number {
  if (batchSize <= 1 || batchIndex <= 0) return 0;
  const step = reason === "draw" ? DRAW_STAGGER_STEP_SEC : DEFAULT_STAGGER_STEP_SEC;
  const maxSpan = Math.min(MAX_BATCH_STAGGER_SPAN_SEC, step * (batchSize - 1));
  return Number(((maxSpan * batchIndex) / (batchSize - 1)).toFixed(4));
}

function isBoardPileZone(zone: LiveMovementZone): boolean {
  return zone === "library" || zone === "graveyard" || zone === "exile";
}

function isVisibleActorZone(zone: LiveMovementZone): boolean {
  return zone === "battlefield" || zone === "hand" || zone === "stack" || zone === "command";
}

/**
 * Translate a viewer-safe Phase 1 `LiveMovementFrame` into deterministic,
 * privacy-safe physical journey plans.
 *
 * Guarantees:
 * - `"replay-seek"` and `"snapshot-reset"` ALWAYS return `resetImmediate: true`
 *   with ZERO invented forward transitions.
 * - `breaksContinuity: true` NEVER sets `preserveActor: true`.
 * - Replacement effects ALWAYS follow the authoritative destination zone.
 * - 1:Many splits (`separate`) preserve the primary destination actor and spawn
 *   secondary components from the source's live pose.
 * - Many:1 merges (`merge`) preserve the primary host actor and glide secondary
 *   sources into the host before retiring them on settle.
 * - Simultaneous batch events sharing `batchId` receive coordinated stagger.
 */
export function planAuthoritativeJourneys(
  frame: LiveMovementFrame | null | undefined,
): PlannedMovementFrame {
  if (!frame) {
    return {
      mode: "forward",
      resetImmediate: false,
      fromEventSequence: "0",
      toEventSequence: "0",
      journeys: [],
    };
  }

  if (frame.continuityMode !== "forward") {
    return {
      mode: frame.continuityMode,
      resetImmediate: true,
      fromEventSequence: frame.fromEventSequence,
      toEventSequence: frame.toEventSequence,
      journeys: [],
    };
  }

  if (frame.events.length === 0) {
    return {
      mode: "forward",
      resetImmediate: false,
      fromEventSequence: frame.fromEventSequence,
      toEventSequence: frame.toEventSequence,
      journeys: [],
    };
  }

  const MAX_ANON_BATCH_EXPAND = 8;
  const endpointRepeatCount = (ep: LiveMovementEndpoint | null): number => {
    if (!ep || ep.visibility !== "anonymous" || !ep.count || ep.count <= 1) return 1;
    return Math.min(MAX_ANON_BATCH_EXPAND, Math.floor(ep.count));
  };

  // Count exact emitted journey entries per `batchId` for coordinated stagger.
  const batchTotals = new Map<string, number>();
  for (const ev of frame.events) {
    let count: number;
    if (ev.reason === "shuffle") {
      count = 1;
    } else if (ev.reason === "copy-ceased") {
      count = Math.max(1, ev.sources.length);
    } else if (ev.reason === "token-created" || (ev.sources.length === 0 && ev.destinations.length > 0)) {
      count = Math.max(1, ev.destinations.length);
    } else if (ev.reason === "separate" && ev.sources.length === 1 && ev.destinations.length > 1) {
      count = ev.destinations.length;
    } else if (ev.reason === "merge" && ev.sources.length > 1 && ev.destinations.length === 1) {
      count = ev.sources.length;
    } else {
      const pairs = Math.max(1, ev.sources.length, ev.destinations.length);
      count = 0;
      for (let i = 0; i < pairs; i += 1) {
        const s = ev.sources[i] ?? (ev.sources.length === 1 ? ev.sources[0]! : null);
        const d = ev.destinations[i] ?? (ev.destinations.length === 1 ? ev.destinations[0]! : null);
        count += Math.max(endpointRepeatCount(s), endpointRepeatCount(d));
      }
    }
    batchTotals.set(ev.batchId, (batchTotals.get(ev.batchId) ?? 0) + count);
  }
  const batchCursor = new Map<string, number>();
  const nextBatchIndex = (batchId: string): { index: number; total: number } => {
    const index = batchCursor.get(batchId) ?? 0;
    batchCursor.set(batchId, index + 1);
    return { index, total: batchTotals.get(batchId) ?? 1 };
  };

  const journeys: PlannedZoneJourney[] = [];

  for (const ev of frame.events) {
    const { eventSequence, batchId, category, reason, breaksContinuity } = ev;

    if (reason === "shuffle") {
      const { index, total } = nextBatchIndex(batchId);
      const target = ev.destinations[0] ?? ev.sources[0] ?? null;
      journeys.push({
        kind: "library-shuffle",
        eventSequence,
        batchId,
        batchIndex: index,
        batchSize: total,
        delaySec: computeBatchStaggerSec(index, total, reason),
        category,
        reason,
        breaksContinuity: true,
        source: target,
        destination: target,
        preserveActor: false,
        flipFaceDown: false,
        flipFaceUp: false,
      });
      continue;
    }

    if (
      category === "combat" ||
      reason === "declare-attacker" ||
      reason === "declare-blocker" ||
      reason === "combat-damage" ||
      reason === "remove-from-combat"
    ) {
      const pairCount = Math.max(1, ev.sources.length, ev.destinations.length);
      for (let i = 0; i < pairCount; i += 1) {
        const { index, total } = nextBatchIndex(batchId);
        journeys.push({
          kind: "combat-event",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec: computeBatchStaggerSec(index, total, reason),
          category: "combat",
          reason,
          breaksContinuity,
          source: ev.sources[i] ?? ev.sources[0] ?? null,
          destination: ev.destinations[i] ?? ev.destinations[0] ?? null,
          preserveActor: !breaksContinuity,
          flipFaceDown: false,
          flipFaceUp: false,
        });
      }
      continue;
    }

    if (reason === "copy-ceased") {
      for (const src of ev.sources) {
        const { index, total } = nextBatchIndex(batchId);
        journeys.push({
          kind: "copy-cease",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec: computeBatchStaggerSec(index, total, reason),
          category,
          reason,
          breaksContinuity: true,
          source: src,
          destination: null,
          preserveActor: false,
          flipFaceDown: false,
          flipFaceUp: false,
        });
      }
      continue;
    }

    if (reason === "token-created" || (ev.sources.length === 0 && ev.destinations.length > 0)) {
      for (const dst of ev.destinations) {
        const { index, total } = nextBatchIndex(batchId);
        journeys.push({
          kind: "token-spawn",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec: computeBatchStaggerSec(index, total, reason),
          category,
          reason,
          breaksContinuity,
          source: null,
          destination: dst,
          preserveActor: false,
          flipFaceDown: false,
          flipFaceUp: false,
        });
      }
      continue;
    }

    // 1:Many Split (Mutate / Meld separation)
    if (reason === "separate" && ev.sources.length === 1 && ev.destinations.length > 1) {
      const src = ev.sources[0]!;
      for (let i = 0; i < ev.destinations.length; i += 1) {
        const dst = ev.destinations[i]!;
        const { index, total } = nextBatchIndex(batchId);
        const primary = i === 0 && !breaksContinuity && src.visibility === "known" && dst.visibility === "known";
        journeys.push({
          kind: primary
            ? (isBoardPileZone(dst.zone) ? "pile-departure" : "actor-transfer")
            : "split-spawn",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec: computeBatchStaggerSec(index, total, reason),
          category,
          reason,
          breaksContinuity: primary ? false : breaksContinuity,
          source: src,
          destination: dst,
          preserveActor: primary && isVisibleActorZone(dst.zone),
          flipFaceDown: dst.zone === "library",
          flipFaceUp: src.zone === "library" && dst.visibility === "known",
        });
      }
      continue;
    }

    // Many:1 Merge (Mutate / Meld merge)
    if (reason === "merge" && ev.sources.length > 1 && ev.destinations.length === 1) {
      const dst = ev.destinations[0]!;
      const hostIdx = Math.max(
        0,
        ev.sources.findIndex(
          (s) => s.zone === "battlefield" && s.visibility === "known",
        ),
      );
      for (let i = 0; i < ev.sources.length; i += 1) {
        const src = ev.sources[i]!;
        const { index, total } = nextBatchIndex(batchId);
        const isHost = i === hostIdx && !breaksContinuity && src.visibility === "known" && dst.visibility === "known";
        journeys.push({
          kind: isHost ? "actor-transfer" : "merge-consume",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec: computeBatchStaggerSec(index, total, reason),
          category,
          reason,
          breaksContinuity: isHost ? false : breaksContinuity,
          source: src,
          destination: dst,
          preserveActor: isHost,
          flipFaceDown: false,
          flipFaceUp: false,
        });
      }
      continue;
    }

    // General 1:1 or paired N:N zone journeys
    const pairCount = Math.max(ev.sources.length, ev.destinations.length);
    for (let i = 0; i < pairCount; i += 1) {
      const src = ev.sources[i] ?? (ev.sources.length === 1 ? ev.sources[0]! : null);
      const dst = ev.destinations[i] ?? (ev.destinations.length === 1 ? ev.destinations[0]! : null);
      const { index, total } = nextBatchIndex(batchId);
      const delaySec = computeBatchStaggerSec(index, total, reason);

      if (!src && dst) {
        journeys.push({
          kind: "token-spawn",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec,
          category,
          reason,
          breaksContinuity,
          source: null,
          destination: dst,
          preserveActor: false,
          flipFaceDown: false,
          flipFaceUp: false,
        });
        continue;
      }

      if (src && !dst) {
        journeys.push({
          kind: src.zone === "stack" ? "copy-cease" : "pile-departure",
          eventSequence,
          batchId,
          batchIndex: index,
          batchSize: total,
          delaySec,
          category,
          reason,
          breaksContinuity: true,
          source: src,
          destination: null,
          preserveActor: false,
          flipFaceDown: false,
          flipFaceUp: false,
        });
        continue;
      }

      if (!src || !dst) continue;

      const srcIsPile = isBoardPileZone(src.zone);
      const dstIsPile = isBoardPileZone(dst.zone);
      const srcIsVisible = isVisibleActorZone(src.zone);
      const dstIsVisible = isVisibleActorZone(dst.zone);
      const canPreserve =
        !breaksContinuity &&
        src.visibility === "known" &&
        dst.visibility === "known" &&
        srcIsVisible &&
        dstIsVisible;

      const flipFaceDown =
        dst.zone === "library" ||
        (dst.zone === "hand" && dst.visibility === "anonymous");
      const flipFaceUp =
        src.zone === "library" &&
        dst.visibility === "known" &&
        (dst.zone === "hand" || dst.zone === "battlefield" || dst.zone === "graveyard" || dst.zone === "exile");

      let kind: PlannedZoneJourneyKind;
      if (canPreserve) {
        kind = "actor-transfer";
      } else if (srcIsPile && dstIsPile) {
        // e.g. mill (library -> graveyard), library -> exile, graveyard -> exile, graveyard -> library
        kind = "transient-travel";
      } else if (srcIsPile && dstIsVisible) {
        // e.g. draw (library -> hand), reanimate (graveyard -> battlefield), return from exile, search
        kind = "pile-arrival";
      } else if (srcIsVisible && (dstIsPile || dst.visibility === "anonymous")) {
        // e.g. instant/sorcery resolves (stack -> graveyard), counter -> graveyard/exile,
        // opponent Remand (stack -> anonymous hand), discard (hand -> graveyard),
        // destroy/sacrifice (battlefield -> graveyard), exile, put-top/put-bottom (-> library)
        kind = "pile-departure";
      } else {
        // e.g. opponent draw (anonymous library -> anonymous hand) or outside/sideboard transitions
        kind = dstIsVisible ? "pile-arrival" : "transient-travel";
      }

      const repeats = Math.max(endpointRepeatCount(src), endpointRepeatCount(dst));
      for (let r = 0; r < repeats; r += 1) {
        const repBatch = r === 0 ? { index, total } : nextBatchIndex(batchId);
        journeys.push({
          kind,
          eventSequence,
          batchId,
          batchIndex: repBatch.index,
          batchSize: repBatch.total,
          delaySec: computeBatchStaggerSec(repBatch.index, repBatch.total, reason),
          category,
          reason,
          breaksContinuity,
          source: src,
          destination: dst,
          preserveActor: canPreserve,
          flipFaceDown,
          flipFaceUp,
        });
      }
    }
  }

  return {
    mode: "forward",
    resetImmediate: false,
    fromEventSequence: frame.fromEventSequence,
    toEventSequence: frame.toEventSequence,
    journeys,
  };
}

const ZERO_VELOCITY: MovementLifecycleVelocitySnapshot = {
  linear: { x: 0, y: 0, z: 0 },
  angular: { x: 0, y: 0, z: 0 },
  speed: 0,
};

/**
 * Typed movement lifecycle hook bus (`pickup -> leave -> travel -> impact -> settle`)
 * shared across zone travel, resolution, combat choreography, opening hand, and
 * physical decisions so Stage 7 VFX & audio can subscribe with zero coupling.
 */
export class MovementLifecycleBus {
  private readonly allListeners = new Set<MovementLifecycleListener>();
  private readonly phaseListeners: Record<
    MovementLifecyclePhase,
    Set<MovementLifecycleListener>
  > = {
    pickup: new Set(),
    leave: new Set(),
    travel: new Set(),
    impact: new Set(),
    settle: new Set(),
  };

  onLifecycle(listener: MovementLifecycleListener): () => void {
    this.allListeners.add(listener);
    return () => {
      this.allListeners.delete(listener);
    };
  }

  onPhase(
    phase: MovementLifecyclePhase,
    listener: MovementLifecycleListener,
  ): () => void {
    this.phaseListeners[phase].add(listener);
    return () => {
      this.phaseListeners[phase].delete(listener);
    };
  }

  emit(event: MovementLifecycleEvent): void {
    for (const listener of this.allListeners) {
      try {
        listener(event);
      } catch {
        // Isolate subscriber errors so card physics never stalls.
      }
    }
    for (const listener of this.phaseListeners[event.phase]) {
      try {
        listener(event);
      } catch {
        // Isolate subscriber errors.
      }
    }
  }

  emitQuick(options: {
    phase: MovementLifecyclePhase;
    visualId: string;
    actorInstanceId: number;
    reason: string;
    fromSpace: CardCoordinateSpace;
    toSpace: CardCoordinateSpace;
    progress: number;
    velocity?: MovementLifecycleVelocitySnapshot | undefined;
    batchId?: string | undefined;
    category?: string | undefined;
    interrupted?: boolean | undefined;
    meta?: MovementLifecycleMetadata | undefined;
  }): void {
    this.emit({
      phase: options.phase,
      visualId: options.visualId,
      actorInstanceId: options.actorInstanceId,
      reason: options.reason,
      fromSpace: options.fromSpace,
      toSpace: options.toSpace,
      progress: options.progress,
      velocity: options.velocity ?? ZERO_VELOCITY,
      batchId: options.batchId,
      category: options.category,
      interrupted: options.interrupted,
      meta: options.meta,
    });
  }

  clear(): void {
    this.allListeners.clear();
    for (const phase of Object.keys(this.phaseListeners) as MovementLifecyclePhase[]) {
      this.phaseListeners[phase].clear();
    }
  }
}

/**
 * Pure combat posture calculation for attacking and blocking permanents so
 * attacker advance/deselect and blocker approach/shift live under one shared
 * physical coordinate computation.
 */
export function computeCombatPostureOffset(options: {
  cardX: number;
  cardY: number;
  cardWidth: number;
  stageHeight: number;
  isAttacking: boolean;
  attackerTargetPos?: { x: number; y: number } | null | undefined;
  blockedAttackerPos?: { x: number; y: number } | null | undefined;
}): { dx: number; dy: number; pitchRad: number; liftUnits: number } {
  if (options.isAttacking) {
    const dir = Math.sign(options.stageHeight * 0.5 - options.cardY) || -1;
    let dx = 0;
    if (options.attackerTargetPos) {
      const tx = options.attackerTargetPos.x - options.cardX;
      const ty = options.attackerTargetPos.y - options.cardY;
      const dist = Math.hypot(tx, ty);
      if (dist > 1) {
        dx = Math.max(-options.cardWidth * 0.14, Math.min(options.cardWidth * 0.14, (tx / dist) * options.cardWidth * 0.16));
      }
    }
    return {
      dx,
      dy: dir * options.cardWidth * 0.23,
      pitchRad: dir * -0.055,
      liftUnits: 0.04,
    };
  }
  if (options.blockedAttackerPos) {
    const vx = options.blockedAttackerPos.x - options.cardX;
    const vy = options.blockedAttackerPos.y - options.cardY;
    const dist = Math.hypot(vx, vy);
    if (dist > 1) {
      const step = Math.min(options.cardWidth * 0.2, dist * 0.14);
      return {
        dx: (vx / dist) * step,
        dy: (vy / dist) * step,
        pitchRad: Math.sign(vy) * -0.04,
        liftUnits: 0.03,
      };
    }
  }
  return { dx: 0, dy: 0, pitchRad: 0, liftUnits: 0 };
}
