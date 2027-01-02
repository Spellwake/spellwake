import type { ProjectedCardRect } from "@spellwake/game-scene";

/** Middle of the printed Defense stamp, measured in from the landscape card's
 * lower right corner. Splits the difference between a sleeved and a bare edge. */
const INSET_X = 0.072;
const INSET_Y = 0.1;

/**
 * Battles are printed sideways, so their lower right corner is the portrait
 * card's upper right one. The scene projects only the portrait P/T corner.
 * Recover the landscape corner from it: the table camera never rolls, which
 * keeps the near and far edges level while the sides lean toward the horizon.
 */
export function landscapeStatAnchor(
  rect: ProjectedCardRect,
): { x: number; y: number; angleDeg: number } | null {
  const { left, top, width, height, brX, angleDeg } = rect;
  if (brX === undefined || angleDeg === undefined) return null;
  const right = left + width;
  const bottom = top + height;
  const quarter = ((Math.round(angleDeg / 90) % 4) + 4) % 4;
  // Tapped, the face stands on its left end and the stamp is at the lower left.
  if (quarter === 2) {
    return { x: left + width * INSET_Y, y: bottom - height * INSET_X, angleDeg: 90 };
  }
  if (quarter !== 1) return null;
  // Positive when the near left corner sits right of the far one, as it does
  // on the right half of the table. There the near right corner is outermost.
  const lean = height / Math.tan((angleDeg * Math.PI) / 180);
  const nearLeft = left + Math.max(0, lean);
  const nearRight = lean >= 0
    ? right
    : Math.min(right, Math.max(right + lean, nearLeft + (brX - nearLeft + 0.055 * lean) / 0.025));
  return {
    x: nearRight - (nearRight - nearLeft) * INSET_X - lean * INSET_Y,
    y: bottom - height * INSET_Y,
    angleDeg: 0,
  };
}
