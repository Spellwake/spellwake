type Point = [number, number];
export type CurvedArrowGeom = [Point, Point, Point, Point];

export function buildCurvedArrow(
  from: { x: number; y: number },
  to: { x: number; y: number },
): CurvedArrowGeom | null {
  const len = Math.hypot(to.x - from.x, to.y - from.y);
  if (len <= 14) return null;
  const cx = (from.x + to.x) / 2;
  // Fade out the lift for vertical links. An arc above both endpoints
  // doubles back on itself when the target is directly above the source.
  const lift = Math.min(110, Math.abs(to.x - from.x) * 0.2);
  const cy = (from.y + to.y) / 2 - lift;
  // Convert the table's quadratic arc to the effect's cubic control points.
  return [
    [from.x, from.y],
    [(from.x + 2 * cx) / 3, (from.y + 2 * cy) / 3],
    [(to.x + 2 * cx) / 3, (to.y + 2 * cy) / 3],
    [to.x, to.y],
  ];
}

export function resolveAnchorTargetPoint(
  rects: ReadonlyMap<
    string,
    {
      left: number;
      top: number;
      right: number;
      bottom: number;
      width: number;
      height: number;
    }
  >,
  stageWidth: number,
  stageHeight: number,
  anchor: string,
  directional = false,
): { x: number; y: number } | null {
  if (anchor.startsWith("seat:")) {
    const board = rects.get(`seat-board:${anchor.slice(5)}`);
    const seat = rects.get(anchor);
    // A close camera can put the seal outside the viewport. Use the same
    // player-bar endpoint for casts, stack entries and attack assignments.
    const x = board && board.left + board.width / 2;
    const y = board && board.top + board.height / 2;
    if (!directional && seat && (
      x === undefined || y === undefined ||
      x < 0 || x > stageWidth || y < 0 || y > stageHeight
    )) {
      return {
        x: Math.max(10, Math.min(stageWidth - 10, seat.left + seat.width / 2)),
        y: seat.top + seat.height / 2,
      };
    }
    if (!board) return null;
    anchor = `seat-board:${anchor.slice(5)}`;
  }
  const rect = rects.get(anchor);
  if (!rect) return null;
  const cx = rect.left + rect.width / 2;
  const cy = rect.top + rect.height / 2;
  // Always point straight to the center of the target card, keeping off-screen
  // arrows connected along the exact vector toward where the card sits on the table.
  return {
    x: Math.max(-1400, Math.min(stageWidth + 1400, cx)),
    y: Math.max(-1400, Math.min(stageHeight + 1400, cy)),
  };
}
