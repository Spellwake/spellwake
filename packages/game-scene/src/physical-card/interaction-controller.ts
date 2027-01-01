import * as THREE from "three";
import type { CardActiveFace } from "./actor-pool";

export {
  CardInteractionController,
  INPUT_PRIORITY_LEVELS,
  createCardDragGripState,
  normalizeCardPointer,
  resolveCardCursor,
  resolveInputPriority,
  updateCardDragGrip,
  type CardCursorKind,
  type CardCursorState,
  type CardDragGripState,
  type CardDragReleaseResult,
  type CardDragUpdateResult,
  type CardInputEventKind,
  type CardRectLike,
  type CardVec2,
  type CardVec3,
  type InputArbitrationDecision,
  type InputArbitrationState,
  type InputPriorityLevel,
  type NormalizedCardPointer,
  type PointerTargetKind,
} from "./card-input";

export type CardTiltMode = "browse" | "inspect" | "held";

export interface CardTiltOptions {
  mode?: CardTiltMode | undefined;
  timeSec?: number | undefined;
  reducedMotion?: boolean | undefined;
  maxPitchDeg?: number | undefined;
  maxYawDeg?: number | undefined;
  scale?: number | undefined;
}

export interface PhysicalCardTiltPose {
  readonly pitchRad: number;
  readonly yawRad: number;
  readonly rollRad: number;
  readonly scale: number;
  readonly quaternion: THREE.Quaternion;
}

export interface PhysicalFlipPose {
  readonly quaternion: THREE.Quaternion;
  readonly liftZ: number;
  readonly angleRad: number;
}

const DEG_TO_RAD = Math.PI / 180;

/**
 * Single source of truth for physical card pointer tilt across match inspection,
 * hover previews, and menu surfaces.
 */
export function computePhysicalCardTilt(
  nx: number,
  ny: number,
  options: CardTiltOptions = {},
): PhysicalCardTiltPose {
  const mode = options.mode ?? "inspect";
  const scale =
    options.scale ??
    (mode === "inspect" ? 1 : mode === "browse" ? 1.03 : 1.02);

  if (options.reducedMotion) {
    return {
      pitchRad: 0,
      yawRad: 0,
      rollRad: 0,
      scale: mode === "browse" ? 1 : scale,
      quaternion: new THREE.Quaternion(),
    };
  }

  const clampedX = Math.max(-1, Math.min(1, nx));
  const clampedY = Math.max(-1, Math.min(1, ny));
  const timeSec = options.timeSec ?? 0;

  let pitchDeg: number;
  let yawDeg: number;
  let rollDeg = 0;

  if (mode === "inspect") {
    // Matches the proven landing-page physical inspector response (up to ~16°).
    const maxPitch = options.maxPitchDeg ?? 13;
    const maxYaw = options.maxYawDeg ?? 12;
    const ambientPitch = timeSec > 0 ? 3 * Math.sin(timeSec * 1.21) : 0;
    const ambientYaw = timeSec > 0 ? 4 * Math.sin(timeSec * 0.92) : 0;
    pitchDeg = -(maxPitch * Math.tanh(clampedY) + ambientPitch);
    yawDeg = maxYaw * Math.tanh(clampedX) + ambientYaw;
  } else if (mode === "held") {
    const maxPitch = options.maxPitchDeg ?? 12;
    const maxYaw = options.maxYawDeg ?? 14;
    pitchDeg = -maxPitch * Math.tanh(clampedY);
    yawDeg = maxYaw * Math.tanh(clampedX);
    rollDeg = -7 * Math.tanh(clampedX);
  } else {
    // Browse / grid hover tilt.
    const maxPitch = options.maxPitchDeg ?? 7;
    const maxYaw = options.maxYawDeg ?? 8;
    pitchDeg = -clampedY * maxPitch;
    yawDeg = clampedX * maxYaw;
  }

  const pitchRad = pitchDeg * DEG_TO_RAD;
  const yawRad = yawDeg * DEG_TO_RAD;
  const rollRad = rollDeg * DEG_TO_RAD;
  const quaternion = new THREE.Quaternion().setFromEuler(
    new THREE.Euler(pitchRad, yawRad, rollRad, "ZYX"),
  );

  return { pitchRad, yawRad, rollRad, scale, quaternion };
}

/**
 * Compute a smooth physical 180-degree Y-axis double-faced card flip rotation
 * and clearance lift (`liftZ`) so the card rotates cleanly without clipping the table.
 */
export function computePhysicalFlipPose(
  targetFace: CardActiveFace,
  progress: number,
  options?: {
    baseQuaternion?: THREE.Quaternion | undefined;
    liftHeight?: number | undefined;
    reducedMotion?: boolean | undefined;
  },
): PhysicalFlipPose {
  const clamped = Math.max(0, Math.min(1, progress));
  const eased = options?.reducedMotion
    ? clamped >= 0.5
      ? 1
      : 0
    : clamped * clamped * (3 - 2 * clamped);
  const startAngle = targetFace === "back" ? 0 : Math.PI;
  const endAngle = targetFace === "back" ? Math.PI : 0;
  const angleRad = THREE.MathUtils.lerp(startAngle, endAngle, eased);

  const flipQuat = new THREE.Quaternion().setFromAxisAngle(
    new THREE.Vector3(0, 1, 0),
    angleRad,
  );
  const quaternion = options?.baseQuaternion
    ? options.baseQuaternion.clone().multiply(flipQuat).normalize()
    : flipQuat;

  const liftHeight = options?.reducedMotion ? 0 : (options?.liftHeight ?? 0.35);
  const liftZ = Math.sin(Math.PI * eased) * liftHeight;

  return { quaternion, liftZ, angleRad };
}
