/** Cards per second with the pointer hard against the edge. */
const FASTEST = 15;

/**
 * How fast a pile should move under a pointer resting near either side.
 * Negative moves toward the first card. Zero means the pointer is clear of
 * both edges, above or below the fan, or the pile has nothing more that way.
 */
export function pileEdgePanSpeed({
  x,
  y,
  width,
  top,
  bottom,
  scroll,
  maxScroll,
}: {
  x: number;
  y: number;
  width: number;
  /** Vertical reach of the fan. Corners above and below it stay quiet. */
  top: number;
  bottom: number;
  scroll: number;
  maxScroll: number;
}): number {
  if (maxScroll <= 0 || y < top || y > bottom || x < 0 || x > width) return 0;
  const zone = Math.max(48, Math.min(220, width * 0.15));
  const side = x < zone ? -1 : x > width - zone ? 1 : 0;
  if (!side || (side < 0 ? scroll <= 0 : scroll >= maxScroll)) return 0;
  const depth = 1 - (side < 0 ? x : width - x) / zone;
  // Square the depth so the inner half of the zone creeps card by card.
  return side * FASTEST * Math.max(0.05, depth * depth);
}

/** Ease toward the wanted speed, so entering and leaving the zone never jolts. */
export function easePanSpeed(current: number, wanted: number, dtSec: number): number {
  const next = current + (wanted - current) * (1 - Math.exp(-dtSec * 9));
  return wanted === 0 && Math.abs(next) < 0.12 ? 0 : next;
}
