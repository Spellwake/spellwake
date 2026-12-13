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
): { x: number; y: number } | null {
  if (anchor.startsWith("seat:")) {
    // Always point to the player's actual 3D seat position on the table (never up
    // to the top HUD bar chip), keeping off-screen seat arrows pointing cleanly toward their board.
    const boardRect = rects.get(`seat-board:${anchor.slice(5)}`);
    if (!boardRect) return null;
    const cx = boardRect.left + boardRect.width / 2;
    const cy = boardRect.top + boardRect.height / 2;
    return {
      x: Math.max(-1400, Math.min(stageWidth + 1400, cx)),
      y: Math.max(-1400, Math.min(stageHeight + 1400, cy)),
    };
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
