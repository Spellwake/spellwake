export interface CurvedArrowGeom {
  path: string;
  head: string;
  tip: { x: number; y: number };
}

export function buildCurvedArrow(
  from: { x: number; y: number },
  to: { x: number; y: number },
): CurvedArrowGeom | null {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const len = Math.hypot(dx, dy);
  if (len <= 14) return null;
  const lift = Math.min(110, len * 0.2);
  const cx = (from.x + to.x) / 2;
  const cy = Math.min(from.y, to.y) - lift;
  const tx = to.x - cx;
  const ty = to.y - cy;
  const tLen = Math.hypot(tx, ty) || 1;
  const ux = tx / tLen;
  const uy = ty / tLen;
  const px = -uy;
  const py = ux;
  const headLen = 16;
  const headHalf = 7.5;
  const baseX = to.x - ux * headLen;
  const baseY = to.y - uy * headLen;
  return {
    path: `M ${from.x.toFixed(1)} ${from.y.toFixed(1)} Q ${cx.toFixed(1)} ${cy.toFixed(1)} ${baseX.toFixed(1)} ${baseY.toFixed(1)}`,
    head: `${to.x.toFixed(1)},${to.y.toFixed(1)} ${(baseX + px * headHalf).toFixed(1)},${(baseY + py * headHalf).toFixed(1)} ${(baseX - px * headHalf).toFixed(1)},${(baseY - py * headHalf).toFixed(1)}`,
    tip: to,
  };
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
