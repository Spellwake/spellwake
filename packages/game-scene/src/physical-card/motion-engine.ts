import * as THREE from "three";
import {
  cloneCardPose,
  copyCardPose,
  createCardPose,
  type CardCoordinateSpace,
  type CardPose,
  type CardPoseInput,
} from "./coordinate-spaces";
import type {
  ActionHandle,
  CardActorRegistry,
  CreateCardActorInput,
  PhysicalCardActor,
  VisualCardId,
} from "./actor-registry";

export type CardMotionProfileKey =
  | "handLift"
  | "handReturn"
  | "inspectEnter"
  | "inspectReturn"
  | "tapUntap"
  | "pileExpand"
  | "pileCollapse"
  | "releaseToCasting"
  | "castingToStack"
  | "stackToDestination"
  | "zoneTravel"
  | "dragFollow"
  | "immediate";

export interface CardMotionProfile {
  readonly key: CardMotionProfileKey;
  /** Nominal duration in milliseconds. */
  readonly durationMs: number;
  /** Critically-damped spring convergence multiplier (`omega = stiffnessFactor / durationSec`). */
  readonly stiffnessFactor: number;
  /** Optional subtle physical lift arc perpendicular to travel (scene units). */
  readonly arcHeight: number;
  /** Normalized progress in `[0, 1]` where the `impact` lifecycle hook fires. */
  readonly impactProgress: number;
  readonly positionEpsilon: number;
  readonly angleEpsilonRad: number;
  readonly scaleEpsilon: number;
}

/**
 * Initial motion tuning targets for responsive, interruptible physical card motion.
 */
export const CARD_MOTION_PROFILES: Readonly<Record<CardMotionProfileKey, CardMotionProfile>> = {
  handLift: {
    key: "handLift",
    durationMs: 165, // 140-190ms
    stiffnessFactor: 6.2,
    arcHeight: 0,
    impactProgress: 0.9,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  handReturn: {
    key: "handReturn",
    durationMs: 125, // 100-150ms
    stiffnessFactor: 6.4,
    arcHeight: 0,
    impactProgress: 0.92,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  inspectEnter: {
    key: "inspectEnter",
    durationMs: 210, // 180-240ms
    stiffnessFactor: 6.0,
    arcHeight: 0.08,
    impactProgress: 0.92,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  inspectReturn: {
    key: "inspectReturn",
    durationMs: 165, // 140-190ms
    stiffnessFactor: 6.2,
    arcHeight: 0.05,
    impactProgress: 0.92,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  tapUntap: {
    key: "tapUntap",
    durationMs: 155, // 130-180ms
    stiffnessFactor: 6.4,
    arcHeight: 0.03,
    impactProgress: 0.88,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  pileExpand: {
    key: "pileExpand",
    durationMs: 240, // 200-280ms
    stiffnessFactor: 5.8,
    arcHeight: 0.12,
    impactProgress: 0.9,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  pileCollapse: {
    key: "pileCollapse",
    durationMs: 195, // 160-230ms
    stiffnessFactor: 6.0,
    arcHeight: 0.08,
    impactProgress: 0.92,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  releaseToCasting: {
    key: "releaseToCasting",
    durationMs: 220, // 180-260ms
    stiffnessFactor: 6.0,
    arcHeight: 0.1,
    impactProgress: 0.9,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  castingToStack: {
    key: "castingToStack",
    durationMs: 165, // 130-200ms
    stiffnessFactor: 6.2,
    arcHeight: 0.06,
    impactProgress: 0.9,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  stackToDestination: {
    key: "stackToDestination",
    durationMs: 285, // 220-350ms
    stiffnessFactor: 5.8,
    arcHeight: 0.18,
    impactProgress: 0.88,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  zoneTravel: {
    key: "zoneTravel",
    durationMs: 260,
    stiffnessFactor: 5.8,
    arcHeight: 0.14,
    impactProgress: 0.88,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  dragFollow: {
    key: "dragFollow",
    durationMs: 65,
    stiffnessFactor: 7.5,
    arcHeight: 0,
    impactProgress: 0.95,
    positionEpsilon: 1e-3,
    angleEpsilonRad: 1e-3,
    scaleEpsilon: 1e-3,
  },
  immediate: {
    key: "immediate",
    durationMs: 0,
    stiffnessFactor: 10,
    arcHeight: 0,
    impactProgress: 1,
    positionEpsilon: 1e-4,
    angleEpsilonRad: 1e-4,
    scaleEpsilon: 1e-4,
  },
};

export type MovementLifecyclePhase = "pickup" | "leave" | "travel" | "impact" | "settle";

export interface MovementLifecycleVelocitySnapshot {
  linear: { x: number; y: number; z: number };
  angular: { x: number; y: number; z: number };
  speed: number;
}

export interface MovementLifecycleImpactSeam {
  readonly at: { readonly x: number; readonly y: number; readonly z: number };
  readonly dir: { readonly x: number; readonly z: number };
  readonly span: number;
  readonly flash: number;
  readonly sparks: number;
  readonly delay?: number | undefined;
}

export interface MovementLifecycleMetadata {
  /** Authoritative card or object key/handle when available. */
  readonly key?: string | undefined;
  /** World-space position of the card at this lifecycle moment (when applicable). */
  readonly worldPos?: { readonly x: number; readonly z: number } | undefined;
  /** World-space origin position (e.g. spell cast or strike origin). */
  readonly originPos?: { readonly x: number; readonly z: number } | undefined;
  /** Authoritative color hex for restrained color-attuned magical treatments. */
  readonly colorHex?: number | undefined;
  /** Card classification hints for physical contact & restrained VFX tuning. */
  readonly isLand?: boolean | undefined;
  readonly isPermanent?: boolean | undefined;
  readonly isAbility?: boolean | undefined;
  readonly isViewer?: boolean | undefined;
  readonly impactTier?: "subtle" | "standard" | "heavy" | "epic" | undefined;
  /** Combat power or damage magnitude when applicable. */
  readonly power?: number | undefined;
  /** True when a combat strike targets a player seat directly. */
  readonly targetIsSeat?: boolean | undefined;
  /** Exact collision seam for physical combat strike contact VFX. */
  readonly impactSeam?: MovementLifecycleImpactSeam | undefined;
  /** Coordinated batch index & size (board wipes, multi-land taps, multi-draws). */
  readonly batchIndex?: number | undefined;
  readonly batchSize?: number | undefined;
  /** Authoritative continuity mode; FX coordinators strictly suppress non-forward modes. */
  readonly continuityMode?: "forward" | "snapshot-reset" | "replay-seek" | undefined;
  /** Pre-scheduled delay (seconds) until visual accent/contact (e.g. strike or departure). */
  readonly accentDelaySec?: number | undefined;
  /** Departure animation speed scale (e.g. 0.55 in fast mode). */
  readonly speedScale?: number | undefined;
  /** Pile kind for pile expand/collapse (`"graveyard" | "exile" | "library" | ...`). */
  readonly pileKind?: string | undefined;
  /** Departure visual kind when integrated with `card-departure.ts`. */
  readonly departureKind?: "rip" | "burn" | "hand" | "library" | undefined;
}

export interface MovementLifecycleEvent {
  readonly phase: MovementLifecyclePhase;
  readonly visualId: VisualCardId;
  readonly actorInstanceId: number;
  readonly reason: string;
  readonly fromSpace: CardCoordinateSpace;
  readonly toSpace: CardCoordinateSpace;
  readonly progress: number;
  readonly velocity: MovementLifecycleVelocitySnapshot;
  readonly batchId?: string | undefined;
  readonly category?: string | undefined;
  readonly interrupted?: boolean | undefined;
  readonly meta?: MovementLifecycleMetadata | undefined;
}

export type MovementLifecycleListener = (event: MovementLifecycleEvent) => void;

export interface MoveActorOptions {
  visualId: VisualCardId;
  toSpace: CardCoordinateSpace;
  toPose: CardPoseInput;
  profile?: CardMotionProfileKey | CardMotionProfile | undefined;
  reason?: string | undefined;
  batchId?: string | undefined;
  category?: string | undefined;
  /** Optional delay in seconds before departure begins (e.g., staggered batch sweeps). */
  delaySec?: number | undefined;
  /** Update the actor's resting pose alongside the destination (default false). */
  updateRestingPose?: boolean | undefined;
  /** Override engine reducedMotion setting for this move. */
  reducedMotion?: boolean | undefined;
  /** Callback fired once when this movement settles (not called if interrupted). */
  onSettle?: ((actor: PhysicalCardActor) => void) | undefined;
}

/**
 * Lightweight structural adapter for viewer-safe `sources[] -> destinations[]`
 * movement events, decoupled from any specific transport package.
 */
export type MovementContinuityMode =
  | "continuous"
  | "split"
  | "merge"
  | "anonymous"
  | "spawn"
  | "cease";

export interface MovementEndpointRef {
  visualId?: VisualCardId | null | undefined;
  actionHandle?: ActionHandle | null | undefined;
  zone: string;
  seatId?: string | null | undefined;
  index?: number | null | undefined;
}

export interface MovementTransitionEvent {
  batchId?: string | null | undefined;
  category: string;
  reason: string;
  continuityMode: MovementContinuityMode;
  breaksContinuity: boolean;
  sources: readonly MovementEndpointRef[];
  destinations: readonly MovementEndpointRef[];
}

export interface MovementDestinationPlan {
  space: CardCoordinateSpace;
  pose: CardPoseInput;
  profile?: CardMotionProfileKey | CardMotionProfile | undefined;
  delaySec?: number | undefined;
  updateRestingPose?: boolean | undefined;
  createInput?: Omit<CreateCardActorInput, "visualId"> | undefined;
  poolOnSettle?: boolean | undefined;
  retireOnSettle?: boolean | undefined;
}

export interface MovementTransitionResolver {
  resolveDestination(
    endpoint: MovementEndpointRef,
    transition: MovementTransitionEvent,
    endpointIndex: number,
  ): MovementDestinationPlan | null;
  allocateVisualId?(
    endpoint: MovementEndpointRef,
    transition: MovementTransitionEvent,
    endpointIndex: number,
  ): VisualCardId;
}

interface ActiveMotionTrack {
  readonly visualId: VisualCardId;
  readonly fromSpace: CardCoordinateSpace;
  readonly toSpace: CardCoordinateSpace;
  readonly profile: CardMotionProfile;
  readonly reason: string;
  readonly batchId?: string | undefined;
  readonly category?: string | undefined;
  readonly startPosition: THREE.Vector3;
  readonly targetPose: CardPose;
  readonly totalDistance: number;
  readonly totalAngle: number;
  readonly totalScaleDelta: number;
  delayRemainingSec: number;
  elapsedSec: number;
  leftOrigin: boolean;
  impactEmitted: boolean;
  pendingArcImpulse: boolean;
  retireOnCancel?: boolean | undefined;
  onSettle?: ((actor: PhysicalCardActor) => void) | undefined;
}

export interface CardMotionEngineOptions {
  registry: CardActorRegistry;
  reducedMotion?: boolean | undefined;
}

// Analytical critically-damped harmonic oscillator step for a scalar coordinate.
function stepCriticallyDampedScalar(
  current: number,
  target: number,
  velocity: number,
  omega: number,
  dt: number,
): [nextValue: number, nextVelocity: number] {
  const displacement = current - target;
  const decay = Math.exp(-omega * dt);
  const coeff = velocity + omega * displacement;
  const nextValue = target + (displacement + coeff * dt) * decay;
  const nextVelocity = (velocity - omega * coeff * dt) * decay;
  return [nextValue, nextVelocity];
}

function stepCriticallyDampedVec3(
  current: THREE.Vector3,
  target: THREE.Vector3,
  velocity: THREE.Vector3,
  omega: number,
  dt: number,
): void {
  const [nx, vx] = stepCriticallyDampedScalar(current.x, target.x, velocity.x, omega, dt);
  const [ny, vy] = stepCriticallyDampedScalar(current.y, target.y, velocity.y, omega, dt);
  const [nz, vz] = stepCriticallyDampedScalar(current.z, target.z, velocity.z, omega, dt);
  current.set(nx, ny, nz);
  velocity.set(vx, vy, vz);
}

const scratchErrQuat = new THREE.Quaternion();
const scratchAxis = new THREE.Vector3();
const scratchRotVec = new THREE.Vector3();
const scratchStepQuat = new THREE.Quaternion();
const scratchZeroVec = new THREE.Vector3(0, 0, 0);

/**
 * Shortest-arc quaternion error angle in radians `[0, PI]`.
 */
function quaternionAngleBetween(a: THREE.Quaternion, b: THREE.Quaternion): number {
  const dot = Math.min(1, Math.abs(a.dot(b)));
  return 2 * Math.acos(dot);
}

/**
 * Critically-damped quaternion spring in parent-space tangent coordinates (`q_err = current * target^-1`),
 * matching the parent-space `angular` velocity frame used by `transferPoseWithMatrices` and preserving
 * spin continuity across interrupts and coordinate-space transfers with zero gimbal lock.
 */
function stepCriticallyDampedQuaternion(
  current: THREE.Quaternion,
  target: THREE.Quaternion,
  angularVelocity: THREE.Vector3,
  omega: number,
  dt: number,
): number {
  // Parent-space left-error quaternion: q_err = current * target^-1
  scratchErrQuat.copy(target).invert().premultiply(current).normalize();
  if (scratchErrQuat.w < 0) {
    scratchErrQuat.set(
      -scratchErrQuat.x,
      -scratchErrQuat.y,
      -scratchErrQuat.z,
      -scratchErrQuat.w,
    );
  }

  const sinHalf = Math.hypot(scratchErrQuat.x, scratchErrQuat.y, scratchErrQuat.z);
  const angle = 2 * Math.atan2(sinHalf, scratchErrQuat.w);

  if (sinHalf > 1e-7) {
    scratchAxis.set(
      scratchErrQuat.x / sinHalf,
      scratchErrQuat.y / sinHalf,
      scratchErrQuat.z / sinHalf,
    );
    scratchRotVec.copy(scratchAxis).multiplyScalar(angle);
  } else {
    scratchRotVec.set(0, 0, 0);
  }

  stepCriticallyDampedVec3(scratchRotVec, scratchZeroVec, angularVelocity, omega, dt);

  const nextAngle = scratchRotVec.length();
  if (nextAngle > 1e-7) {
    scratchAxis.copy(scratchRotVec).divideScalar(nextAngle);
    scratchStepQuat.setFromAxisAngle(scratchAxis, nextAngle);
    current.copy(scratchStepQuat).multiply(target).normalize();
  } else {
    current.copy(target).normalize();
  }
  return nextAngle;
}

function velocitySnapshot(actor: PhysicalCardActor): MovementLifecycleVelocitySnapshot {
  const { linear, angular } = actor.physical.velocity;
  return {
    linear: { x: linear.x, y: linear.y, z: linear.z },
    angular: { x: angular.x, y: angular.y, z: angular.z },
    speed: linear.length(),
  };
}

function resolveProfile(
  profile?: CardMotionProfileKey | CardMotionProfile | undefined,
): CardMotionProfile {
  if (!profile) return CARD_MOTION_PROFILES.zoneTravel;
  if (typeof profile === "string") return CARD_MOTION_PROFILES[profile];
  return profile;
}

/**
 * Single frame-rate-independent, interruptible motion engine with a typed
 * lifecycle hook bus (`pickup -> leave -> travel -> impact -> settle`).
 */
export class CardMotionEngine {
  private readonly registry: CardActorRegistry;
  private readonly tracks = new Map<VisualCardId, ActiveMotionTrack>();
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

  private reducedMotion: boolean;
  private syntheticIdCounter = 0;

  constructor(options: CardMotionEngineOptions) {
    this.registry = options.registry;
    this.reducedMotion = Boolean(options.reducedMotion);
  }

  get isReducedMotion(): boolean {
    return this.reducedMotion;
  }

  setReducedMotion(enabled: boolean): void {
    this.reducedMotion = enabled;
  }

  get activeMotionCount(): number {
    return this.tracks.size;
  }

  isMoving(visualId: VisualCardId): boolean {
    return this.tracks.has(visualId);
  }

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

  /**
   * Command an actor to move to a destination pose & coordinate space starting
   * from its **exact current pose and velocity** (interrupting any active motion
   * smoothly without snapping back or resetting).
   */
  moveActorTo(options: MoveActorOptions): boolean {
    const actor = this.registry.getByVisualId(options.visualId);
    if (!actor || actor.retired || actor.pooled) return false;

    const previousTrack = this.tracks.get(options.visualId);
    if (previousTrack?.retireOnCancel) {
      // A concealed breaksContinuity departure cannot be resurrected via interruption.
      this.tracks.delete(options.visualId);
      this.registry.retireActor(options.visualId, { breaksContinuity: true });
      return false;
    }

    const fromSpace = actor.physical.space;
    const toSpace = options.toSpace;
    const targetPose = createCardPose(options.toPose);
    const profile = resolveProfile(options.profile);
    const reason = options.reason ?? profile.key;
    const wasInterrupted = this.tracks.has(options.visualId);

    // Preserve exact visible world pose & velocity when changing coordinate spaces.
    if (fromSpace !== toSpace) {
      this.registry.transferSpace(options.visualId, toSpace);
    }

    actor.physical.destinationSpace = toSpace;
    copyCardPose(actor.physical.destinationPose, targetPose);
    if (options.updateRestingPose) {
      actor.physical.restingSpace = toSpace;
      copyCardPose(actor.physical.restingPose, targetPose);
    }

    const useImmediate =
      (options.reducedMotion ?? this.reducedMotion) || profile.durationMs <= 0;

    if (useImmediate) {
      this.tracks.delete(options.visualId);
      actor.interaction.moving = true;
      this.emit({
        phase: "pickup",
        visualId: actor.identity.visualId,
        actorInstanceId: actor.rendering.actorInstanceId,
        reason,
        fromSpace,
        toSpace,
        progress: 0,
        velocity: velocitySnapshot(actor),
        batchId: options.batchId,
        category: options.category,
        interrupted: wasInterrupted,
      });
      this.emit({
        phase: "leave",
        visualId: actor.identity.visualId,
        actorInstanceId: actor.rendering.actorInstanceId,
        reason,
        fromSpace,
        toSpace,
        progress: 0,
        velocity: velocitySnapshot(actor),
        batchId: options.batchId,
        category: options.category,
        interrupted: wasInterrupted,
      });

      copyCardPose(actor.physical.pose, targetPose);
      actor.physical.velocity.linear.set(0, 0, 0);
      actor.physical.velocity.angular.set(0, 0, 0);
      actor.physical.velocity.scale.set(0, 0, 0);
      actor.interaction.moving = false;
      this.registry.syncActorTransform(actor);

      this.emit({
        phase: "impact",
        visualId: actor.identity.visualId,
        actorInstanceId: actor.rendering.actorInstanceId,
        reason,
        fromSpace,
        toSpace,
        progress: 1,
        velocity: velocitySnapshot(actor),
        batchId: options.batchId,
        category: options.category,
        interrupted: wasInterrupted,
      });
      this.emit({
        phase: "settle",
        visualId: actor.identity.visualId,
        actorInstanceId: actor.rendering.actorInstanceId,
        reason,
        fromSpace,
        toSpace,
        progress: 1,
        velocity: velocitySnapshot(actor),
        batchId: options.batchId,
        category: options.category,
        interrupted: wasInterrupted,
      });
      options.onSettle?.(actor);
      return true;
    }

    const totalDistance = actor.physical.pose.position.distanceTo(targetPose.position);
    const totalAngle = quaternionAngleBetween(
      actor.physical.pose.quaternion,
      targetPose.quaternion,
    );
    const totalScaleDelta = actor.physical.pose.scale.distanceTo(targetPose.scale);

    const delayRemainingSec = Math.max(0, options.delaySec ?? 0);
    const wantsArcImpulse = !wasInterrupted && profile.arcHeight > 0 && totalDistance > 0.05;

    const track: ActiveMotionTrack = {
      visualId: options.visualId,
      fromSpace,
      toSpace,
      profile,
      reason,
      batchId: options.batchId,
      category: options.category,
      startPosition: actor.physical.pose.position.clone(),
      targetPose: cloneCardPose(targetPose),
      totalDistance,
      totalAngle,
      totalScaleDelta,
      delayRemainingSec,
      elapsedSec: 0,
      leftOrigin: false,
      impactEmitted: false,
      pendingArcImpulse: wantsArcImpulse,
      onSettle: options.onSettle,
    };

    this.tracks.set(options.visualId, track);
    actor.interaction.moving = true;

    this.emit({
      phase: "pickup",
      visualId: actor.identity.visualId,
      actorInstanceId: actor.rendering.actorInstanceId,
      reason,
      fromSpace,
      toSpace,
      progress: 0,
      velocity: velocitySnapshot(actor),
      batchId: options.batchId,
      category: options.category,
      interrupted: wasInterrupted,
    });

    if (this.tracks.get(options.visualId) !== track || actor.retired || actor.pooled) {
      return true;
    }

    if (track.delayRemainingSec === 0) {
      this.beginTrackDeparture(actor, track, wasInterrupted);
    }

    return true;
  }

  private beginTrackDeparture(
    actor: PhysicalCardActor,
    track: ActiveMotionTrack,
    interrupted = false,
  ): void {
    if (track.leftOrigin) return;
    track.leftOrigin = true;
    if (track.pendingArcImpulse) {
      track.pendingArcImpulse = false;
      const durationSec = Math.max(0.001, track.profile.durationMs / 1000);
      const omega = track.profile.stiffnessFactor / durationSec;
      const liftImpulse = track.profile.arcHeight * omega * Math.E;
      if (track.toSpace === "world") {
        actor.physical.velocity.linear.y += liftImpulse;
      } else {
        actor.physical.velocity.linear.z += liftImpulse;
      }
    }
    this.emit({
      phase: "leave",
      visualId: actor.identity.visualId,
      actorInstanceId: actor.rendering.actorInstanceId,
      reason: track.reason,
      fromSpace: track.fromSpace,
      toSpace: track.toSpace,
      progress: 0,
      velocity: velocitySnapshot(actor),
      batchId: track.batchId,
      category: track.category,
      interrupted,
    });
  }

  /**
   * Return an actor smoothly from its current live pose/velocity back to its resting pose.
   */
  returnActorToRest(
    visualId: VisualCardId,
    profile: CardMotionProfileKey | CardMotionProfile = "inspectReturn",
    reason = "return-to-rest",
  ): boolean {
    const actor = this.registry.getByVisualId(visualId);
    if (!actor) return false;
    return this.moveActorTo({
      visualId,
      toSpace: actor.physical.restingSpace,
      toPose: actor.physical.restingPose,
      profile,
      reason,
    });
  }

  cancelMotion(visualId: VisualCardId): void {
    const track = this.tracks.get(visualId);
    if (!track) return;
    this.tracks.delete(visualId);
    if (track.retireOnCancel) {
      this.registry.retireActor(visualId, { breaksContinuity: true });
      return;
    }
    const actor = this.registry.getByVisualId(visualId);
    if (actor) {
      actor.interaction.moving = false;
    }
  }

  /**
   * Advance all active card motions by `dtSec` seconds.
   * Uses the exact analytical critically-damped spring so trajectories are
   * frame-rate-independent across 60Hz, 120Hz, 240Hz, and lag spikes.
   *
   * Returns `true` if any actors are still in motion after this step.
   */
  step(dtSec: number): boolean {
    if (this.tracks.size === 0) return false;
    const clampedDt = Math.max(0, Math.min(0.25, dtSec));
    if (clampedDt === 0) return this.tracks.size > 0;

    for (const [visualId, track] of Array.from(this.tracks.entries())) {
      const actor = this.registry.getByVisualId(visualId);
      if (!actor || actor.retired || actor.pooled) {
        this.tracks.delete(visualId);
        continue;
      }

      let effectiveDt = clampedDt;
      if (track.delayRemainingSec > 0) {
        if (track.delayRemainingSec >= clampedDt) {
          track.delayRemainingSec -= clampedDt;
          continue;
        }
        effectiveDt = clampedDt - track.delayRemainingSec;
        track.delayRemainingSec = 0;
      }

      if (!track.leftOrigin) {
        this.beginTrackDeparture(actor, track, false);
        if (this.tracks.get(visualId) !== track || actor.retired || actor.pooled) {
          continue;
        }
      }

      track.elapsedSec += effectiveDt;
      const durationSec = Math.max(0.001, track.profile.durationMs / 1000);
      const omega = track.profile.stiffnessFactor / durationSec;

      stepCriticallyDampedVec3(
        actor.physical.pose.position,
        track.targetPose.position,
        actor.physical.velocity.linear,
        omega,
        effectiveDt,
      );
      const remainingAngle = stepCriticallyDampedQuaternion(
        actor.physical.pose.quaternion,
        track.targetPose.quaternion,
        actor.physical.velocity.angular,
        omega,
        effectiveDt,
      );
      stepCriticallyDampedVec3(
        actor.physical.pose.scale,
        track.targetPose.scale,
        actor.physical.velocity.scale,
        omega,
        effectiveDt,
      );

      const remainingPos = actor.physical.pose.position.distanceTo(
        track.targetPose.position,
      );
      const remainingScale = actor.physical.pose.scale.distanceTo(
        track.targetPose.scale,
      );

      // Normalized progress combines geometric completion and elapsed ratio.
      const posProg =
        track.totalDistance > 1e-5
          ? 1 - Math.min(1, remainingPos / track.totalDistance)
          : 1;
      const angProg =
        track.totalAngle > 1e-5
          ? 1 - Math.min(1, remainingAngle / track.totalAngle)
          : 1;
      const scaleProg =
        track.totalScaleDelta > 1e-5
          ? 1 - Math.min(1, remainingScale / track.totalScaleDelta)
          : 1;
      const geomProgress = Math.min(posProg, angProg, scaleProg);
      const timeProgress = Math.min(1, track.elapsedSec / durationSec);
      const progress = Math.max(0, Math.min(1, Math.max(geomProgress, timeProgress * 0.85)));

      this.registry.syncActorTransform(actor);

      const speedLinear = actor.physical.velocity.linear.length();
      const speedAngular = actor.physical.velocity.angular.length();
      const speedScale = actor.physical.velocity.scale.length();

      const settled =
        (remainingPos <= track.profile.positionEpsilon &&
          remainingAngle <= track.profile.angleEpsilonRad &&
          remainingScale <= track.profile.scaleEpsilon &&
          speedLinear <= 0.05 &&
          speedAngular <= 0.05 &&
          speedScale <= 0.05) ||
        track.elapsedSec >= durationSec * 2.5;

      if (!settled) {
        this.emit({
          phase: "travel",
          visualId,
          actorInstanceId: actor.rendering.actorInstanceId,
          reason: track.reason,
          fromSpace: track.fromSpace,
          toSpace: track.toSpace,
          progress,
          velocity: velocitySnapshot(actor),
          batchId: track.batchId,
          category: track.category,
        });
        if (this.tracks.get(visualId) !== track || actor.retired || actor.pooled) {
          continue;
        }
      }

      if (!track.impactEmitted && (progress >= track.profile.impactProgress || settled)) {
        track.impactEmitted = true;
        this.emit({
          phase: "impact",
          visualId,
          actorInstanceId: actor.rendering.actorInstanceId,
          reason: track.reason,
          fromSpace: track.fromSpace,
          toSpace: track.toSpace,
          progress: settled ? 1 : progress,
          velocity: velocitySnapshot(actor),
          batchId: track.batchId,
          category: track.category,
        });
        if (this.tracks.get(visualId) !== track || actor.retired || actor.pooled) {
          continue;
        }
      }

      if (settled) {
        copyCardPose(actor.physical.pose, track.targetPose);
        actor.physical.velocity.linear.set(0, 0, 0);
        actor.physical.velocity.angular.set(0, 0, 0);
        actor.physical.velocity.scale.set(0, 0, 0);
        actor.interaction.moving = false;
        this.registry.syncActorTransform(actor);
        this.tracks.delete(visualId);

        this.emit({
          phase: "settle",
          visualId,
          actorInstanceId: actor.rendering.actorInstanceId,
          reason: track.reason,
          fromSpace: track.fromSpace,
          toSpace: track.toSpace,
          progress: 1,
          velocity: velocitySnapshot(actor),
          batchId: track.batchId,
          category: track.category,
        });
        track.onSettle?.(actor);
      }
    }

    return this.tracks.size > 0;
  }

  /**
   * Apply a viewer-safe `sources[] -> destinations[]` movement transition event
   * directly onto the persistent actor registry and motion engine.
   */
  applyMovementTransition(
    transition: MovementTransitionEvent,
    resolver: MovementTransitionResolver,
  ): VisualCardId[] {
    const movedVisualIds: VisualCardId[] = [];
    const batchId = transition.batchId ?? undefined;

    const findSourceActor = (
      endpoint: MovementEndpointRef | undefined,
    ): PhysicalCardActor | undefined => {
      if (!endpoint) return undefined;
      if (endpoint.visualId) {
        const byVisual = this.registry.getByVisualId(endpoint.visualId);
        if (byVisual) return byVisual;
      }
      if (endpoint.actionHandle) {
        return this.registry.getByActionHandle(endpoint.actionHandle);
      }
      return undefined;
    };

    // Pre-resolve ALL sources before mutating any actionHandle index so batched
    // handle swaps/rotations (e.g. H1->H2, H2->H1) never alias or strand actors.
    const resolvedSources = transition.sources.map((src) => findSourceActor(src));

    const buildSettleHandler = (
      plan: MovementDestinationPlan,
      forcePool = false,
      forceRetire = false,
    ): ((settled: PhysicalCardActor) => void) | undefined => {
      if (forceRetire || plan.retireOnSettle) {
        return (settled) => {
          this.registry.retireActor(settled.identity.visualId, {
            breaksContinuity: forceRetire,
          });
        };
      }
      if (forcePool || plan.poolOnSettle) {
        return (settled) => {
          this.registry.poolActor(settled.identity.visualId);
        };
      }
      return undefined;
    };

    if (transition.breaksContinuity || transition.continuityMode === "anonymous") {
      // Concealed transition: unbind source handles immediately so zero linkable IDs
      // survive across concealed boundaries, optionally animate to destination, and retire.
      if (resolvedSources.every((s) => !s) && transition.destinations.length > 0) {
        // Concealed-source arrival (e.g., drawing from hidden library -> hand).
        for (let i = 0; i < transition.destinations.length; i++) {
          const dst = transition.destinations[i]!;
          const plan = resolver.resolveDestination(dst, transition, i);
          if (!plan) continue;
          const visualId =
            dst.visualId ??
            resolver.allocateVisualId?.(dst, transition, i) ??
            `anonymous:${++this.syntheticIdCounter}`;
          const created = this.registry.acquireActor({
            visualId,
            actionHandle: dst.actionHandle ?? null,
            ownerSeatId: dst.seatId ?? "unknown",
            zone: dst.zone,
            space: plan.space,
            pose: plan.pose,
            ...plan.createInput,
          });
          this.moveActorTo({
            visualId: created.identity.visualId,
            toSpace: plan.space,
            toPose: plan.pose,
            profile: plan.profile ?? "zoneTravel",
            reason: transition.reason,
            batchId,
            category: transition.category,
            delaySec: plan.delaySec,
            updateRestingPose: plan.updateRestingPose ?? true,
            onSettle: buildSettleHandler(plan),
          });
          movedVisualIds.push(created.identity.visualId);
        }
        return movedVisualIds;
      }

      for (let i = 0; i < resolvedSources.length; i++) {
        const actor = resolvedSources[i];
        if (!actor) continue;
        // Immediately detach action handle before departure so concealed card cannot be correlated.
        this.registry.rebindActionHandle(actor.identity.visualId, null);
        const dst = transition.destinations[Math.min(i, transition.destinations.length - 1)];
        const plan = dst ? resolver.resolveDestination(dst, transition, i) : null;
        if (plan) {
          this.moveActorTo({
            visualId: actor.identity.visualId,
            toSpace: plan.space,
            toPose: plan.pose,
            profile: plan.profile ?? "zoneTravel",
            reason: transition.reason,
            batchId,
            category: transition.category,
            delaySec: plan.delaySec,
            onSettle: buildSettleHandler(plan, false, true),
          });
          const activeTrack = this.tracks.get(actor.identity.visualId);
          if (activeTrack) activeTrack.retireOnCancel = true;
          movedVisualIds.push(actor.identity.visualId);
        } else {
          this.cancelMotion(actor.identity.visualId);
          this.registry.retireActor(actor.identity.visualId, {
            breaksContinuity: true,
          });
        }
      }
      return movedVisualIds;
    }

    if (transition.continuityMode === "cease") {
      for (const actor of resolvedSources) {
        if (!actor) continue;
        this.cancelMotion(actor.identity.visualId);
        this.registry.retireActor(actor.identity.visualId);
      }
      return movedVisualIds;
    }

    if (transition.continuityMode === "spawn") {
      for (let i = 0; i < transition.destinations.length; i++) {
        const dst = transition.destinations[i]!;
        const plan = resolver.resolveDestination(dst, transition, i);
        if (!plan) continue;
        const visualId =
          dst.visualId ??
          resolver.allocateVisualId?.(dst, transition, i) ??
          `spawn:${++this.syntheticIdCounter}`;
        const created = this.registry.acquireActor({
          visualId,
          actionHandle: dst.actionHandle ?? null,
          ownerSeatId: dst.seatId ?? "unknown",
          zone: dst.zone,
          space: plan.space,
          pose: plan.pose,
          ...plan.createInput,
        });
        this.moveActorTo({
          visualId: created.identity.visualId,
          toSpace: plan.space,
          toPose: plan.pose,
          profile: plan.profile ?? "zoneTravel",
          reason: transition.reason,
          batchId,
          category: transition.category,
          delaySec: plan.delaySec,
          updateRestingPose: plan.updateRestingPose ?? true,
          onSettle: buildSettleHandler(plan),
        });
        movedVisualIds.push(created.identity.visualId);
      }
      return movedVisualIds;
    }

    if (transition.continuityMode === "split") {
      const primarySource = resolvedSources[0];
      for (let i = 0; i < transition.destinations.length; i++) {
        const dst = transition.destinations[i]!;
        const plan = resolver.resolveDestination(dst, transition, i);
        if (!plan) continue;
        let actor: PhysicalCardActor;
        if (i === 0 && primarySource) {
          actor = primarySource;
          if (dst.actionHandle !== undefined) {
            this.registry.rebindActionHandle(actor.identity.visualId, dst.actionHandle);
          }
          actor.identity.zone = dst.zone;
        } else {
          const visualId =
            dst.visualId ??
            resolver.allocateVisualId?.(dst, transition, i) ??
            `split:${++this.syntheticIdCounter}`;
          actor = this.registry.acquireActor({
            visualId,
            actionHandle: dst.actionHandle ?? null,
            ownerSeatId: dst.seatId ?? primarySource?.identity.ownerSeatId ?? "unknown",
            zone: dst.zone,
            space: primarySource?.physical.space ?? plan.space,
            pose: primarySource?.physical.pose ?? plan.pose,
            ...plan.createInput,
          });
        }
        this.moveActorTo({
          visualId: actor.identity.visualId,
          toSpace: plan.space,
          toPose: plan.pose,
          profile: plan.profile ?? "zoneTravel",
          reason: transition.reason,
          batchId,
          category: transition.category,
          delaySec: plan.delaySec,
          updateRestingPose: plan.updateRestingPose ?? true,
          onSettle: buildSettleHandler(plan),
        });
        movedVisualIds.push(actor.identity.visualId);
      }
      return movedVisualIds;
    }

    // "continuous" (1:1 or batched pairs) and "merge" (many:1)
    const dstCount = transition.destinations.length;
    let mergePrimaryAssigned = false;
    for (let i = 0; i < Math.max(resolvedSources.length, dstCount); i++) {
      const actor = resolvedSources[i];
      const dst =
        transition.continuityMode === "merge"
          ? transition.destinations[0]
          : transition.destinations[i];
      if (!dst || !actor) continue;
      const plan = resolver.resolveDestination(dst, transition, i);
      if (!plan) continue;

      const isSecondaryMerge =
        transition.continuityMode === "merge" && mergePrimaryAssigned;
      if (transition.continuityMode === "merge" && !mergePrimaryAssigned) {
        mergePrimaryAssigned = true;
      }

      if (!isSecondaryMerge) {
        if (dst.actionHandle !== undefined) {
          this.registry.rebindActionHandle(actor.identity.visualId, dst.actionHandle);
        }
        actor.identity.zone = dst.zone;
      } else {
        this.registry.rebindActionHandle(actor.identity.visualId, null);
      }

      this.moveActorTo({
        visualId: actor.identity.visualId,
        toSpace: plan.space,
        toPose: plan.pose,
        profile: plan.profile ?? "zoneTravel",
        reason: transition.reason,
        batchId,
        category: transition.category,
        delaySec: plan.delaySec,
        updateRestingPose: plan.updateRestingPose ?? !isSecondaryMerge,
        onSettle: buildSettleHandler(plan, isSecondaryMerge, false),
      });
      movedVisualIds.push(actor.identity.visualId);
    }

    return movedVisualIds;
  }

  dispose(): void {
    this.tracks.clear();
    this.allListeners.clear();
    for (const set of Object.values(this.phaseListeners)) {
      set.clear();
    }
  }

  private emit(event: MovementLifecycleEvent): void {
    for (const listener of this.phaseListeners[event.phase]) {
      try {
        listener(event);
      } catch {
        // Isolate subscriber errors so card physics never stalls.
      }
    }
    for (const listener of this.allListeners) {
      try {
        listener(event);
      } catch {
        // Isolate subscriber errors so card physics never stalls.
      }
    }
  }
}
