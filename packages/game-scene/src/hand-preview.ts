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

/** Apply a finite ease-out to the remaining distance. Interrupting the lift
 * starts the return from the current pose, even between two render frames. */
export function handLiftAlpha(elapsed: number, dt: number, raised: boolean, fast: boolean): number {
  const duration = (raised ? 0.10 : 0.075) * (fast ? 0.7 : 1);
  const left = duration - elapsed;
  return left <= dt ? 1 : 1 - (1 - dt / left) ** 3;
}
