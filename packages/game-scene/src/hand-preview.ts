import type { ProjectedCardRect } from "./live-match-scene";

/** Keep the reading face clear of the portrait, lower life badge and side chips.
 * Work from the resting slot, never the animated face, so hover cannot oscillate. */
export function handPreviewY(
  x: number,
  y: number,
  width: number,
  height: number,
  seals: Iterable<ProjectedCardRect>,
  clearTop: number,
): number {
  const half = height / 2;
  const topLimit = clearTop + half + 8;
  let center = y;
  for (const seal of seals) {
    const radius = seal.width / 2;
    const reach = radius + 88; // Two columns of resources at full pool.
    if (Math.abs(x - seal.centerX) > width / 2 + reach) continue;
    const above = seal.centerY - Math.max(radius, 34) - 10 - half;
    if (above < topLimit || seal.centerY + radius + 12 < y - half) continue;
    center = Math.min(center, above);
  }
  return center;
}
