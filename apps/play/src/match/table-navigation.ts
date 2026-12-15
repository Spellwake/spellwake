import type { FixedTableSlot } from "./table-model";

/** The direction is the pull of the tabletop, opposite the seat being approached. */
export function pulledSeat(
  seats: readonly FixedTableSlot[],
  origin: string,
  dx: number,
  dy: number,
  span: number,
  previous: string | null,
): string {
  const length = Math.hypot(dx, dy);
  const start = seats.find((s) => s.seatId === origin);
  if (!start || length < Math.max(44, Math.min(115, span * 0.118))) {
    return origin;
  }
  // Measure row and column travel in seats. Perspective shortens the far
  // row on screen but a diagonal pull should still land diagonally.
  const steps = Math.max(1, Math.min(2.25, length / (span * 0.31)));
  let best = 0.59;
  let winner = origin;
  for (const seat of seats) {
    if (seat === start) continue;
    const x =
      (start.colOffset - seat.colOffset) / (seats.length === 4 ? 1.24 : 1);
    const y = seat.top === start.top ? 0 : seat.top ? 1 : -1;
    const cosine = (dx * x + dy * y) / (length * Math.hypot(x, y));
    if (cosine < 0.61) continue;
    const distancePenalty = 0.065 * Math.abs(steps - Math.max(1, Math.abs(x)));
    const score =
      cosine - distancePenalty + (seat.seatId === previous ? 0.018 : 0);
    if (score > best) {
      best = score;
      winner = seat.seatId;
    }
  }
  return winner;
}
