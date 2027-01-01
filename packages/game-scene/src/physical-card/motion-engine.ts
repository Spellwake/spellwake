import type * as THREE from "three";
import type { VisualCardId } from "./actor-pool";
import type { CardCoordinateSpace } from "./coordinate-spaces";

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
 * Motion tuning targets for responsive, interruptible critically-damped card motion.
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

export interface CriticallyDampedSpringOptions {
  /** Settling distance threshold in local scene units (default 0.003). */
  readonly positionEpsilon?: number | undefined;
  /** Settling linear speed threshold in units/sec (default 0.01). */
  readonly velocityEpsilon?: number | undefined;
  /** When true (e.g. `reducedMotion` or `replay-seek`), snap immediately and zero velocity. */
  readonly snap?: boolean | undefined;
}

export interface CriticallyDampedSpringStepResult {
  readonly moved: boolean;
  readonly settled: boolean;
}

/**
 * Convert a `CardMotionProfile` into its critically-damped angular frequency
 * (`omega`, rad/s), scaled cleanly for `fastMode`.
 */
export function springOmegaForProfile(
  profile: CardMotionProfile,
  fastMode = false,
): number {
  if (profile.durationMs <= 0) return Number.POSITIVE_INFINITY;
  const durationSec = profile.durationMs / 1000;
  return (profile.stiffnessFactor / durationSec) * (fastMode ? 1.45 : 1);
}

/**
 * Exact analytical critically-damped spring step for a scalar coordinate:
 *   x'' + 2*omega*x' + omega^2*(x - target) = 0
 *
 * Unconditionally stable for any positive `dtSec` with zero numerical overshoot
 * from rest and full velocity continuity across mid-flight target reversals.
 */
export function stepCriticallyDampedSpringScalar(
  current: number,
  target: number,
  velocity: number,
  omega: number,
  dtSec: number,
): { value: number; velocity: number } {
  if (!Number.isFinite(omega) || omega <= 0) {
    return { value: target, velocity: 0 };
  }
  const safeDt = Math.max(0, dtSec);
  if (safeDt <= 0) {
    return { value: current, velocity };
  }
  const disp = current - target;
  const exp = Math.exp(-omega * safeDt);
  const c2 = velocity + omega * disp;
  const value = target + (disp + c2 * safeDt) * exp;
  const nextVelocity = (velocity - omega * c2 * safeDt) * exp;
  return { value, velocity: nextVelocity };
}

/**
 * Advance a 3D position and linear velocity toward `target` using exact
 * analytical critically-damped spring integration.
 *
 * Preserves incoming momentum (`velocity`) across coordinate-space reparenting,
 * interrupted lifts, hover sweeps, and drag releases; only zeros velocity when
 * snapped (`options.snap`) or once both position and speed settle within epsilon.
 */
export function stepCriticallyDampedSpringVec3(
  position: THREE.Vector3,
  target: THREE.Vector3,
  velocity: THREE.Vector3,
  omega: number,
  dtSec: number,
  options?: CriticallyDampedSpringOptions,
): CriticallyDampedSpringStepResult {
  if (options?.snap || !Number.isFinite(omega) || omega <= 0) {
    const moved = !position.equals(target) || velocity.lengthSq() > 0;
    position.copy(target);
    velocity.set(0, 0, 0);
    return { moved, settled: true };
  }

  const posEps = options?.positionEpsilon ?? 0.003;
  const velEps = options?.velocityEpsilon ?? 0.01;
  const posEpsSq = posEps * posEps;
  const velEpsSq = velEps * velEps;

  if (
    position.distanceToSquared(target) <= posEpsSq &&
    velocity.lengthSq() <= velEpsSq
  ) {
    const moved = !position.equals(target) || velocity.lengthSq() > 0;
    position.copy(target);
    velocity.set(0, 0, 0);
    return { moved, settled: true };
  }

  const safeDt = Math.max(0, dtSec);
  if (safeDt <= 0) {
    return { moved: false, settled: false };
  }

  const exp = Math.exp(-omega * safeDt);

  const dx = position.x - target.x;
  const c2x = velocity.x + omega * dx;
  position.x = target.x + (dx + c2x * safeDt) * exp;
  velocity.x = (velocity.x - omega * c2x * safeDt) * exp;

  const dy = position.y - target.y;
  const c2y = velocity.y + omega * dy;
  position.y = target.y + (dy + c2y * safeDt) * exp;
  velocity.y = (velocity.y - omega * c2y * safeDt) * exp;

  const dz = position.z - target.z;
  const c2z = velocity.z + omega * dz;
  position.z = target.z + (dz + c2z * safeDt) * exp;
  velocity.z = (velocity.z - omega * c2z * safeDt) * exp;

  if (
    position.distanceToSquared(target) <= posEpsSq &&
    velocity.lengthSq() <= velEpsSq
  ) {
    position.copy(target);
    velocity.set(0, 0, 0);
    return { moved: true, settled: true };
  }

  return { moved: true, settled: false };
}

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
  /** Shared swish/contact voice slot. Null keeps this strike visual only. */
  readonly strikeVoice?: number | null | undefined;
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
