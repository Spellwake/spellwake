/** A hand card keeps its reading size when picked up. Reserve the action rail. */
export function handPreviewWidth(rest: number, width: number, height: number, available: number): number {
  return Math.min(
    Math.max(rest * 1.78, width / 6),
    height * 0.30,
    width * 0.45,
    Math.max(1, available - 36),
  );
}

/** Anchor the lower edge to the fan, including when the replay bar is visible. */
export function handPreviewY(restY: number, bottom: number, faceHeight: number, clearTop: number): number {
  return Math.max(clearTop + faceHeight / 2 + 8, Math.min(restY, bottom - faceHeight / 2));
}

export const HAND_LIFT_SECONDS = 0.19;

/** Interpolate the remaining distance along a smoothstep curve. Reversing
 * direction starts at the current pose without snapping back to an endpoint. */
export function handLiftAlpha(elapsed: number, dt: number, raised: boolean, fast: boolean): number {
  const duration = (raised ? HAND_LIFT_SECONDS : 0.135) * (fast ? 0.7 : 1);
  if (elapsed + dt >= duration) return 1;
  const remaining = (u: number) => (1 - u) ** 2 * (1 + 2 * u);
  return 1 - remaining((elapsed + dt) / duration) / remaining(elapsed / duration);
}
