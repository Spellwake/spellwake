/**
 * Unified presentation-layer `VisualCardId` registry and movement reconciler.
 *
 * Reconciles every snapshot delivery path (live commands, SSE stream updates,
 * bots, multiplayer, reconnects, spectating, and replay) through one single
 * state machine:
 * - Preserves `VisualCardId` across opaque server handle rotations (`H1 -> H2 -> H3`)
 *   whenever the server supplies authorized forward continuity, including
 *   identical duplicate printings (e.g. two Islands on the battlefield).
 * - Deduplicates repeated event sequences and ignores stale live frames.
 * - Detects sequence gaps and falls back cleanly to `"snapshot-reset"` without
 *   inventing fake movements.
 * - Distinguishes replay timeline seeks (`"replay-seek"`) from genuine forward
 *   transitions (`"forward"`).
 * - Strictly severs `VisualCardId` on `breaksContinuity: true` and never
 *   assigns or correlates visual identities across anonymous/concealed boundaries.
 */
import type {
  PlayerMovementContinuityMode,
  PlayerMovementEndpoint,
  PlayerMovementEvent,
  PlayerSnapshot,
} from "@spellwake/application-contracts";

/** Presentation-local visual card identifier. Never sent over the wire. */
export type VisualCardId = `vc.${number}`;

/** Delivery channel supplying the snapshot to the reconciler. */
export type MovementDeliveryKind =
  | "live"
  | "command"
  | "stream"
  | "reconnect"
  | "spectator"
  | "replay";

export type ReconciledMovementEndpoint = PlayerMovementEndpoint & {
  /** Resolved presentation visual identity, or `null` for anonymous/concealed motion. */
  readonly visualId: VisualCardId | null;
};

export type ReconciledMovementEvent = Omit<
  PlayerMovementEvent,
  "sources" | "destinations"
> & {
  readonly sources: readonly ReconciledMovementEndpoint[];
  readonly destinations: readonly ReconciledMovementEndpoint[];
};

export type ReconciledMovementFrame = {
  /** True if this frame updated reconciler state; false if stale/duplicate live snapshot. */
  readonly applied: boolean;
  /** True when this frame repeated an already-applied event sequence. */
  readonly deduplicated: boolean;
  /** Delivery channel that produced this frame (e.g. "reconnect", "replay", "stream"). */
  readonly delivery?: MovementDeliveryKind | undefined;
  /** Authoritative continuity mode for this reconciled frame. */
  readonly continuityMode: PlayerMovementContinuityMode;
  /** Exclusive start sequence covered by `events` (equals `toEventSequence` on reset/seek/dup). */
  readonly fromEventSequence: string;
  /** Current snapshot's `throughEventSequence`. */
  readonly toEventSequence: string;
  /** Deterministically ordered reconciled movement events for animation playback. */
  readonly events: readonly ReconciledMovementEvent[];
  /** Current active object handle -> `VisualCardId` table for the snapshot. */
  readonly objectVisualIds: ReadonlyMap<string, VisualCardId>;
  /** Current active stack handle -> `VisualCardId` table for the snapshot. */
  readonly stackVisualIds: ReadonlyMap<string, VisualCardId>;
};

// React can batch a command response and its stream echo into one render.
// Retain the original frame by reference so the scene processes it exactly
// once, whether the first delivery rendered separately or not.
export function movementFrameForDisplay(
  previous: ReconciledMovementFrame | null,
  next: ReconciledMovementFrame,
): ReconciledMovementFrame {
  if (!previous?.events.length || !next.deduplicated ||
      next.toEventSequence !== previous.toEventSequence ||
      next.continuityMode !== "forward" || previous.continuityMode !== "forward" ||
      (next.delivery !== "command" && next.delivery !== "stream")) return next;
  const unchanged = (a: ReadonlyMap<string, VisualCardId>, b: ReadonlyMap<string, VisualCardId>) =>
    a.size === b.size && Array.from(a).every(([key, id]) => b.get(key) === id);
  return unchanged(previous.objectVisualIds, next.objectVisualIds) &&
    unchanged(previous.stackVisualIds, next.stackVisualIds) ? previous : next;
}

export type ReconcileOptions = {
  readonly delivery?: MovementDeliveryKind;
  /** Optional replay disclosure discriminator (e.g. `everyHand: true|false`) so toggling disclosure resets cleanly. */
  readonly disclosureKey?: string;
};

function scopeKeyOf(snapshot: PlayerSnapshot, disclosureKey?: string): string {
  return [
    snapshot.basis.gameId,
    snapshot.basis.contextId,
    snapshot.basis.epoch,
    snapshot.viewerSeatId,
    disclosureKey ?? "",
  ].join(":");
}

/**
 * Stateful unified reconciler maintaining the authoritative presentation
 * `VisualCardId` mapping across all delivery channels.
 */
export class MovementReconciler {
  private nextVisualNumericId = 1;
  private scopeKey: string | null = null;
  private lastEventSequence: bigint | null = null;
  private lastRevision: bigint | null = null;
  private objectToVisual = new Map<string, VisualCardId>();
  private stackToVisual = new Map<string, VisualCardId>();
  private lastFrame: ReconciledMovementFrame | null = null;

  /** Reset all state (e.g. when navigating to a different match/game). */
  reset(): void {
    this.scopeKey = null;
    this.lastEventSequence = null;
    this.lastRevision = null;
    this.objectToVisual.clear();
    this.stackToVisual.clear();
    this.lastFrame = null;
  }

  /** Look up the current `VisualCardId` for a visible object handle. */
  visualIdForObject(handle: string): VisualCardId | undefined {
    return this.objectToVisual.get(handle);
  }

  /** Look up the current `VisualCardId` for a stack entry handle. */
  visualIdForStack(stackHandle: string): VisualCardId | undefined {
    return this.stackToVisual.get(stackHandle);
  }

  /** Return the most recently produced reconciled frame, if any. */
  currentFrame(): ReconciledMovementFrame | null {
    return this.lastFrame;
  }

  /** Reconcile an incoming authoritative `PlayerSnapshot` into the visual registry. */
  reconcile(
    snapshot: PlayerSnapshot,
    options: ReconcileOptions = {},
  ): ReconciledMovementFrame {
    const delivery: MovementDeliveryKind = options.delivery ?? "live";
    const incomingScope = scopeKeyOf(snapshot, options.disclosureKey);
    const incomingSeq = BigInt(snapshot.throughEventSequence);
    const incomingRev = BigInt(snapshot.basis.revision);
    const isReplay = delivery === "replay";
    const resetMode: PlayerMovementContinuityMode = isReplay
      ? "replay-seek"
      : "snapshot-reset";

    // Scope change (new game, context, epoch, viewer, or replay disclosure toggle)
    // always performs a clean reset with zero invented movements.
    if (this.scopeKey !== incomingScope || this.lastEventSequence === null) {
      return this.applyReset(snapshot, incomingScope, incomingSeq, incomingRev, resetMode, delivery);
    }

    // Deduplicate equal or regressed sequences.
    if (incomingSeq < this.lastEventSequence) {
      if (isReplay) {
        return this.applyReset(
          snapshot,
          incomingScope,
          incomingSeq,
          incomingRev,
          "replay-seek",
          delivery,
        );
      }
      // Stale out-of-order live snapshot (e.g. delayed poll arriving after SSE): ignore cleanly.
      return {
        applied: false,
        deduplicated: true,
        delivery,
        continuityMode: "forward",
        fromEventSequence: this.lastEventSequence.toString(),
        toEventSequence: this.lastEventSequence.toString(),
        events: [],
        objectVisualIds: new Map(this.objectToVisual),
        stackVisualIds: new Map(this.stackToVisual),
      };
    }

    if (incomingSeq === this.lastEventSequence) {
      if (this.lastRevision !== null && incomingRev < this.lastRevision) {
        if (isReplay) {
          return this.applyReset(
            snapshot,
            incomingScope,
            incomingSeq,
            incomingRev,
            "replay-seek",
            delivery,
          );
        }
        return {
          applied: false,
          deduplicated: true,
          delivery,
          continuityMode: "forward",
          fromEventSequence: this.lastEventSequence.toString(),
          toEventSequence: this.lastEventSequence.toString(),
          events: [],
          objectVisualIds: new Map(this.objectToVisual),
          stackVisualIds: new Map(this.stackToVisual),
        };
      }
      // Same sequence re-delivered (e.g. SSE frame repeating command-view response,
      // or presentation/offer refresh at same cut). Apply stationary handle continuity
      // if handles rotated on a fresh view, without re-emitting movement events.
      const batch = snapshot.movements;
      if (
        batch &&
        batch.continuityMode === "forward" &&
        batch.handleContinuity?.length
      ) {
        this.applyHandleContinuity(batch.handleContinuity);
      }
      this.syncRegistryToSnapshot(snapshot, false);
      this.lastRevision = incomingRev;
      const frame: ReconciledMovementFrame = {
        applied: true,
        deduplicated: true,
        delivery,
        continuityMode: "forward",
        fromEventSequence: snapshot.throughEventSequence,
        toEventSequence: snapshot.throughEventSequence,
        events: [],
        objectVisualIds: new Map(this.objectToVisual),
        stackVisualIds: new Map(this.stackToVisual),
      };
      this.lastFrame = frame;
      return frame;
    }

    // incomingSeq > lastEventSequence: validate whether we have a contiguous
    // authoritative forward movement batch.
    if (delivery === "reconnect") {
      return this.applyReset(
        snapshot,
        incomingScope,
        incomingSeq,
        incomingRev,
        "snapshot-reset",
        delivery,
      );
    }

    const batch = snapshot.movements;
    if (!batch || batch.continuityMode !== "forward") {
      const mode =
        batch?.continuityMode === "replay-seek" ? "replay-seek" : resetMode;
      return this.applyReset(snapshot, incomingScope, incomingSeq, incomingRev, mode, delivery);
    }

    const batchFrom = BigInt(batch.fromEventSequence);
    const batchTo = BigInt(batch.toEventSequence);

    // Sequence mismatch or gap: fall back cleanly to snapshot-reset / replay-seek
    // without fabricating transitions.
    if (batchTo !== incomingSeq || batchFrom > this.lastEventSequence) {
      return this.applyReset(snapshot, incomingScope, incomingSeq, incomingRev, resetMode, delivery);
    }

    // Filter out any already-applied prefix events if the server batch started
    // slightly before our current `lastEventSequence` (overlapping delivery).
    const activeEvents =
      batchFrom < this.lastEventSequence
        ? batch.events.filter(
            (ev) => BigInt(ev.eventSequence) > this.lastEventSequence!,
          )
        : batch.events;

    // If overlapping delivery trimmed prefix events (or supplied handleContinuity
    // from an earlier sequence), verify frontier handle bindings are coherent;
    // otherwise reset cleanly.
    if (batchFrom < this.lastEventSequence) {
      const knownInSlice = new Set<string>([
        ...this.objectToVisual.keys(),
        ...this.stackToVisual.keys(),
      ]);
      const links = batch.handleContinuity ?? [];
      if (activeEvents.length === 0 && links.length > 0) {
        const allKnown = links.every((link) => knownInSlice.has(link.previousHandle));
        if (!allKnown) {
          return this.applyReset(snapshot, incomingScope, incomingSeq, incomingRev, resetMode, delivery);
        }
      }
      for (const link of links) {
        if (knownInSlice.has(link.previousHandle)) {
          knownInSlice.add(link.currentHandle);
        }
      }
      let coherent = true;
      for (const ev of activeEvents) {
        const isCombatInteraction =
          ev.category === "combat" ||
          ev.reason === "combat-damage" ||
          ev.reason === "declare-attacker" ||
          ev.reason === "declare-blocker" ||
          ev.reason === "remove-from-combat";
        if (!ev.breaksContinuity && !isCombatInteraction) {
          for (const src of ev.sources) {
            if (
              src.visibility === "known" &&
              src.handle !== undefined &&
              !knownInSlice.has(src.handle) &&
              !(src.stackHandle !== undefined && knownInSlice.has(src.stackHandle))
            ) {
              coherent = false;
              break;
            }
          }
        }
        if (!coherent) break;
        for (const dst of ev.destinations) {
          if (dst.visibility === "known") {
            if (dst.handle !== undefined) knownInSlice.add(dst.handle);
            if (dst.stackHandle !== undefined) knownInSlice.add(dst.stackHandle);
          }
        }
      }
      if (!coherent) {
        return this.applyReset(snapshot, incomingScope, incomingSeq, incomingRev, resetMode, delivery);
      }
    }

    // 1. Capture pre-rotation handles (for non-transfer interaction events like
    //    `combat-damage`), then apply stationary handle-rotation continuity first so
    //    non-moving objects (including identical duplicate permanents like two Islands)
    //    preserve their exact VisualCardIds across handle rotations.
    const preRotationObjects = new Map(this.objectToVisual);
    const preRotationStack = new Map(this.stackToVisual);
    if (batch.handleContinuity?.length) {
      this.applyHandleContinuity(batch.handleContinuity);
    }

    // 2. Process movement events in exact deterministic server order.
    const reconciledEvents: ReconciledMovementEvent[] = [];
    for (const ev of activeEvents) {
      reconciledEvents.push(
        this.applyEvent(ev, preRotationObjects, preRotationStack),
      );
    }

    // 3. Synchronize the active registry strictly to the snapshot's current
    //    visible objects and stack entries, pruning departed/transient handles
    //    and allocating fresh VisualCardIds for any newly visible objects.
    this.syncRegistryToSnapshot(snapshot, false);

    const previousSeq = this.lastEventSequence;
    this.lastEventSequence = incomingSeq;
    this.lastRevision = incomingRev;

    const frame: ReconciledMovementFrame = {
      applied: true,
      deduplicated: false,
      delivery,
      continuityMode: "forward",
      fromEventSequence:
        batchFrom < previousSeq
          ? previousSeq.toString()
          : batchFrom < incomingSeq
            ? batch.fromEventSequence
            : snapshot.throughEventSequence,
      toEventSequence: snapshot.throughEventSequence,
      events: reconciledEvents,
      objectVisualIds: new Map(this.objectToVisual),
      stackVisualIds: new Map(this.stackToVisual),
    };
    this.lastFrame = frame;
    return frame;
  }

  private allocateVisualId(): VisualCardId {
    const id: VisualCardId = `vc.${this.nextVisualNumericId}`;
    this.nextVisualNumericId += 1;
    return id;
  }

  private applyReset(
    snapshot: PlayerSnapshot,
    scopeKey: string,
    seq: bigint,
    rev: bigint,
    mode: PlayerMovementContinuityMode,
    delivery: MovementDeliveryKind,
  ): ReconciledMovementFrame {
    this.scopeKey = scopeKey;
    this.lastEventSequence = seq;
    this.lastRevision = rev;
    this.objectToVisual.clear();
    this.stackToVisual.clear();
    this.syncRegistryToSnapshot(snapshot, true);

    const frame: ReconciledMovementFrame = {
      applied: true,
      deduplicated: false,
      delivery,
      continuityMode: mode,
      fromEventSequence: snapshot.throughEventSequence,
      toEventSequence: snapshot.throughEventSequence,
      events: [],
      objectVisualIds: new Map(this.objectToVisual),
      stackVisualIds: new Map(this.stackToVisual),
    };
    this.lastFrame = frame;
    return frame;
  }

  private applyHandleContinuity(
    links: ReadonlyArray<{ previousHandle: string; currentHandle: string }>,
  ): void {
    // Stage rebinds before mutating to prevent any swap collision.
    const nextObjects = new Map<string, VisualCardId>();
    const nextStack = new Map<string, VisualCardId>();
    const consumedObj = new Set<string>();
    const consumedStack = new Set<string>();

    for (const { previousHandle, currentHandle } of links) {
      const objVisual = this.objectToVisual.get(previousHandle);
      if (objVisual !== undefined) {
        nextObjects.set(currentHandle, objVisual);
        consumedObj.add(previousHandle);
      }
      const stackVisual = this.stackToVisual.get(previousHandle);
      if (stackVisual !== undefined) {
        nextStack.set(currentHandle, stackVisual);
        consumedStack.add(previousHandle);
      }
    }

    for (const oldHandle of consumedObj) {
      this.objectToVisual.delete(oldHandle);
    }
    for (const [newHandle, visualId] of nextObjects) {
      this.objectToVisual.set(newHandle, visualId);
    }

    for (const oldHandle of consumedStack) {
      this.stackToVisual.delete(oldHandle);
    }
    for (const [newHandle, visualId] of nextStack) {
      this.stackToVisual.set(newHandle, visualId);
    }
  }

  private lookupEndpointVisual(ep: PlayerMovementEndpoint): VisualCardId | null {
    if (ep.visibility === "anonymous") return null;
    if (ep.handle !== undefined) {
      const found = this.objectToVisual.get(ep.handle);
      if (found !== undefined) return found;
    }
    if (ep.stackHandle !== undefined) {
      const found = this.stackToVisual.get(ep.stackHandle);
      if (found !== undefined) return found;
    }
    return null;
  }

  private retireEndpoint(ep: PlayerMovementEndpoint): void {
    if (ep.handle !== undefined) {
      this.objectToVisual.delete(ep.handle);
    }
    if (ep.stackHandle !== undefined) {
      this.stackToVisual.delete(ep.stackHandle);
    }
  }

  private bindEndpoint(ep: PlayerMovementEndpoint, visualId: VisualCardId): void {
    if (ep.visibility === "anonymous") return;
    if (ep.handle !== undefined) {
      this.objectToVisual.set(ep.handle, visualId);
    }
    if (ep.stackHandle !== undefined) {
      this.stackToVisual.set(ep.stackHandle, visualId);
    }
  }

  private applyEvent(
    event: PlayerMovementEvent,
    preRotationObjects: Map<string, VisualCardId>,
    preRotationStack: Map<string, VisualCardId>,
  ): ReconciledMovementEvent {
    // Combat interactions (declare-attacker, declare-blocker, combat-damage,
    // remove-from-combat) relate distinct actors and NEVER transfer visual
    // identity from source to destination.
    const isCombatInteraction =
      event.category === "combat" ||
      event.reason === "combat-damage" ||
      event.reason === "declare-attacker" ||
      event.reason === "declare-blocker" ||
      event.reason === "remove-from-combat";
    if (isCombatInteraction) {
      const resolveActor = (ep: PlayerMovementEndpoint): VisualCardId | null => {
        const current = this.lookupEndpointVisual(ep);
        if (current !== null) return current;
        if (ep.visibility === "anonymous") return null;
        if (ep.handle !== undefined) {
          const prior = preRotationObjects.get(ep.handle);
          if (prior !== undefined) return prior;
        }
        if (ep.stackHandle !== undefined) {
          const prior = preRotationStack.get(ep.stackHandle);
          if (prior !== undefined) return prior;
        }
        return null;
      };
      const sources: ReconciledMovementEndpoint[] = event.sources.map((src) => ({
        ...src,
        visualId: resolveActor(src),
      }));
      const destinations: ReconciledMovementEndpoint[] = event.destinations.map(
        (dst) => ({
          ...dst,
          visualId: resolveActor(dst),
        }),
      );
      return { ...event, sources, destinations };
    }

    // Resolve all source VisualCardIds before mutating the registry.
    const resolvedSources: ReconciledMovementEndpoint[] = event.sources.map(
      (src) => ({
        ...src,
        visualId: this.lookupEndpointVisual(src),
      }),
    );

    // Retire source handle bindings before writing destination bindings.
    for (const src of event.sources) {
      this.retireEndpoint(src);
    }

    // Hard continuity break (shuffle, concealed boundary, opponent draw, conceal,
    // copy-ceased): NEVER carry any source VisualCardId onto any destination.
    if (event.breaksContinuity) {
      const destinations: ReconciledMovementEndpoint[] = event.destinations.map(
        (dst) => {
          if (
            dst.visibility === "anonymous" ||
            (dst.handle === undefined && dst.stackHandle === undefined)
          ) {
            return { ...dst, visualId: null };
          }
          const freshId = this.allocateVisualId();
          this.bindEndpoint(dst, freshId);
          return { ...dst, visualId: freshId };
        },
      );
      return { ...event, sources: resolvedSources, destinations };
    }

    // Continuity-preserving transitions:
    // - 0 -> N (token/copy creation): fresh VisualCardId per destination.
    // - 1 -> 1 (move, cast, resolve, tap, transform, attach, control-change):
    //   carry exact source VisualCardId onto destination.
    // - 1 -> N (Mutate/Meld split): first known destination inherits source
    //   VisualCardId; additional separated components get fresh VisualCardIds.
    // - N -> 1 (Mutate merge): primary known source (host permanent if battlefield,
    //   else first known source) carries its VisualCardId onto the merged destination.
    const knownSourceIds: VisualCardId[] = [];
    let preferredMergeId: VisualCardId | null = null;
    for (const src of resolvedSources) {
      if (src.visualId !== null) {
        knownSourceIds.push(src.visualId);
        if (src.zone === "battlefield" && preferredMergeId === null) {
          preferredMergeId = src.visualId;
        }
      }
    }

    let primaryConsumed = false;
    const primaryCarryId =
      event.reason === "merge"
        ? (preferredMergeId ?? knownSourceIds[0] ?? null)
        : (knownSourceIds[0] ?? null);

    const destinations: ReconciledMovementEndpoint[] = event.destinations.map(
      (dst, index) => {
        if (
          dst.visibility === "anonymous" ||
          (dst.handle === undefined && dst.stackHandle === undefined)
        ) {
          return { ...dst, visualId: null };
        }
        let assignedId: VisualCardId;
        if (!primaryConsumed && primaryCarryId !== null && index === 0) {
          assignedId = primaryCarryId;
          primaryConsumed = true;
        } else {
          assignedId = this.allocateVisualId();
        }
        this.bindEndpoint(dst, assignedId);
        return { ...dst, visualId: assignedId };
      },
    );

    return {
      ...event,
      sources: resolvedSources,
      destinations,
    };
  }

  private syncRegistryToSnapshot(
    snapshot: PlayerSnapshot,
    freshOnly: boolean,
  ): void {
    const activeObjects = new Set<string>();
    const activeStack = new Set<string>();

    const preExistingObjectHandles = new Set(this.objectToVisual.keys());

    const stackZone = snapshot.zones.find((z) => z.zoneType === "stack");
    const stackZoneObjects = new Set(
      stackZone?.visibility === "visible" ? stackZone.objects : [],
    );

    // Link stack entries that reference a visible `sourceObject` actually in
    // the stack zone (and not a copy) to share the exact same `VisualCardId`.
    // Triggered/activated abilities and spell copies are distinct stack objects
    // and must NEVER inherit their source permanent's or original spell's VisualCardId.
    for (const obj of snapshot.visibleObjects) {
      activeObjects.add(obj.handle);
      if (freshOnly || !this.objectToVisual.has(obj.handle)) {
        this.objectToVisual.set(obj.handle, this.allocateVisualId());
      }
    }

    for (const entry of snapshot.stack) {
      activeStack.add(entry.handle);
      const isCardSpellOnStack =
        !entry.copyOf &&
        entry.sourceObject !== null &&
        stackZoneObjects.has(entry.sourceObject);
      const existingStackVisual = freshOnly
        ? undefined
        : this.stackToVisual.get(entry.handle);
      const sourceAlreadyTracked =
        isCardSpellOnStack &&
        entry.sourceObject !== null &&
        preExistingObjectHandles.has(entry.sourceObject);
      const linkedObjectVisual =
        isCardSpellOnStack && entry.sourceObject !== null
          ? this.objectToVisual.get(entry.sourceObject)
          : undefined;
      if (existingStackVisual !== undefined && !sourceAlreadyTracked) {
        // Preserve continuous stack identity (e.g. face-down stack spells) when
        // the sourceObject handle wasn't independently carried across this cut.
        if (
          isCardSpellOnStack &&
          entry.sourceObject !== null &&
          activeObjects.has(entry.sourceObject)
        ) {
          this.objectToVisual.set(entry.sourceObject, existingStackVisual);
        }
      } else if (linkedObjectVisual !== undefined) {
        this.stackToVisual.set(entry.handle, linkedObjectVisual);
      } else if (freshOnly || !this.stackToVisual.has(entry.handle)) {
        this.stackToVisual.set(entry.handle, this.allocateVisualId());
      }
    }

    // Prune departed and batch-local transient handles (`t1.*`).
    for (const handle of [...this.objectToVisual.keys()]) {
      if (!activeObjects.has(handle)) {
        this.objectToVisual.delete(handle);
      }
    }
    for (const handle of [...this.stackToVisual.keys()]) {
      if (!activeStack.has(handle)) {
        this.stackToVisual.delete(handle);
      }
    }
  }
}
