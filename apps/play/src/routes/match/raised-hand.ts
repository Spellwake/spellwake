import type { ProjectedCardRect } from "@spellwake/game-scene";

type Rect = Pick<ProjectedCardRect, "left" | "top" | "width" | "height">;

/** Badges hang slightly over the edge of their card. */
const OVERHANG = 24;

/**
 * Table badges are DOM above the canvas, so a hand card raised over a permanent
 * would sit behind that permanent's stats. Cut the raised card out of them.
 * The result is a clip-path in the anchor's own coordinates, or "" when the
 * two do not meet, so every other permanent keeps an unclipped overlay.
 */
export function overlayClipBehind(raised: Rect, anchor: Rect): string {
  const l = raised.left - anchor.left;
  const t = raised.top - anchor.top;
  const r = l + raised.width;
  const b = t + raised.height;
  if (r <= -OVERHANG || b <= -OVERHANG || l >= anchor.width + OVERHANG || t >= anchor.height + OVERHANG) return "";
  // Leave room outside the box for badges that overhang it.
  const far = "calc(100% + 99px)";
  const hole = [[l, t], [r, t], [r, b], [l, b], [l, t]]
    .map(([x, y]) => `${Math.round(x! * 2) / 2}px ${Math.round(y! * 2) / 2}px`).join(", ");
  return `polygon(evenodd, -99px -99px, ${far} -99px, ${far} ${far}, -99px ${far}, -99px -99px, ${hole})`;
}
