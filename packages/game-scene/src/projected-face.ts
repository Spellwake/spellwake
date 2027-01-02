/** Stage positions of a portrait card's corners: bottom left, bottom right,
 * top right, top left, as x, y pairs. They turn with the card. */
export type ProjectedCorners = readonly [
  number, number, number, number, number, number, number, number,
];

/**
 * Where a point printed on the card lands on the stage, with `u` across from
 * the portrait left edge and `v` up from the bottom. Follows the card through
 * any tilt, unlike insets measured from its bounding box.
 */
export function projectedFacePoint(
  [x0, y0, x1, y1, x2, y2, x3, y3]: ProjectedCorners,
  u: number,
  v: number,
): { x: number; y: number } {
  const dx1 = x1 - x2, dx2 = x3 - x2, dx3 = x0 - x1 + x2 - x3;
  const dy1 = y1 - y2, dy2 = y3 - y2, dy3 = y0 - y1 + y2 - y3;
  const det = dx1 * dy2 - dx2 * dy1;
  // Edge on, the card has no area to place a mark in.
  const g = det ? (dx3 * dy2 - dx2 * dy3) / det : 0;
  const h = det ? (dx1 * dy3 - dx3 * dy1) / det : 0;
  const w = g * u + h * v + 1;
  return {
    x: ((x1 - x0 + g * x1) * u + (x3 - x0 + h * x3) * v + x0) / w,
    y: ((y1 - y0 + g * y1) * u + (y3 - y0 + h * y3) * v + y0) / w,
  };
}
