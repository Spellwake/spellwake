import { CARD_MOTION_PROFILES, springOmegaForProfile } from "./physical-card";

/** A hand card keeps its reading size when picked up. Reserve the action rail. */
export function handPreviewWidth(rest: number, width: number, height: number, available: number): number {
  return Math.min(
    Math.max(rest * 1.6, width / 6.6),
    height * 0.27,
    width * 0.45,
    Math.max(1, available - 36),
  );
}

/** Anchor the lower edge to the fan, including when the replay bar is visible. */
export function handPreviewY(restY: number, bottom: number, faceHeight: number, clearTop: number): number {
  return Math.max(clearTop + faceHeight / 2 + 8, Math.min(restY, bottom - faceHeight / 2));
}

/** The lift curve is within a thousandth of its target by this age. */
export const HAND_LIFT_SECONDS = 0.6;

/** Share of the remaining size and lean to cover this step, on the same
 * critically damped curve as the card's travel. Reversing direction starts at
 * the current pose without snapping back to an endpoint. */
export function handLiftAlpha(elapsed: number, dt: number, raised: boolean): number {
  if (elapsed + dt >= HAND_LIFT_SECONDS) return 1;
  const omega = springOmegaForProfile(
    raised ? CARD_MOTION_PROFILES.handLift : CARD_MOTION_PROFILES.handReturn,
  );
  const remaining = (t: number) => (1 + omega * t) * Math.exp(-omega * t);
  return 1 - remaining(elapsed + dt) / remaining(elapsed);
}
