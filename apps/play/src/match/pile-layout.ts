import type { FoldedFanPose } from "@spellwake/game-scene";

/** Keep pointer picking in the same resting geometry as the visible fan. */
export function pileSlot(
  pose: FoldedFanPose,
  count: number,
  width: number,
  stride: number,
) {
  return {
    x: pose.x * stride,
    y: -pose.y * Math.min(stride, width * 0.38),
    angle:
      -pose.angle * (count > 7 ? 0.77 : Math.min(0.78, 0.29 * (count - 1))),
    scale: pose.folded ? 0.935 : 0.984,
  };
}

/** Later readable cards cover the right side of earlier cards. The
 * closest center can belong to a card hidden behind the exposed strip. */
export function exposedPileCard(
  poses: readonly FoldedFanPose[],
  first: number,
  width: number,
  stride: number,
  x: number,
  y: number,
  landscape = false,
) {
  for (let i = Math.min(first + 6, poses.length - 1); i >= first; i--) {
    const pose = poses[i];
    if (!pose) continue;
    const slot = pileSlot(pose, poses.length, width, stride);
    const dx = x - slot.x;
    const dy = y - slot.y;
    const cos = Math.cos(slot.angle);
    const sin = Math.sin(slot.angle);
    const half = (width * slot.scale) / 2;
    if (
      Math.abs(dx * cos + dy * sin) <= half &&
      Math.abs(dy * cos - dx * sin) <= half * (landscape ? 63 / 88 : 88 / 63)
    )
      return i;
  }
  return null;
}
