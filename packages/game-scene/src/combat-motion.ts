/** Stagger small groups but bound the total delay on a crowded battlefield. */
export function strikeDelay(index: number, count: number): number {
  return index * Math.min(0.19, 0.45 / Math.max(1, count - 1));
}

/** Brief wind-up, accelerating approach, then a decelerating return.
 * The card clears the table before moving into the next row. */
export function strikePose(seconds: number) {
  if (seconds <= 0 || seconds >= 0.39) return { reach: 0, lift: 0 };
  const windup = Math.min(1, seconds / .05);
  const approach = Math.max(0, (seconds - .05) / .11);
  const retreat = Math.max(0, (seconds - .16) / .23);
  const reach = seconds < .16
    ? -.035 * windup + 1.035 * approach * approach
    : (1 - retreat) ** 2;
  return { reach, lift: Math.sin(Math.PI * seconds / .39) };
}
