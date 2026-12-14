const order = "WUBRGC";

/** Keep the server handle with its color while arranging keyboard and pointer
 * choices together. A pair reads left to right; larger wheels start at noon. */
export function manaSectors<T extends { symbol: string }>(
  options: readonly T[],
) {
  const count = options.length;
  const turn = (2 * Math.PI) / count;
  const radius = count === 1 ? 0 : count === 2 ? 29 : 33;
  return [...options]
    .sort((a, b) => order.indexOf(a.symbol) - order.indexOf(b.symbol))
    .map((option, index) => {
      const angle = count === 2 ? index * turn - Math.PI / 2 : index * turn;
      const points = ["50% 50%"];
      for (let step = 0; step <= 8; step++) {
        const a = angle + turn * (step / 8 - 0.5);
        points.push(`${50 + 60 * Math.sin(a)}% ${50 - 60 * Math.cos(a)}%`);
      }
      return {
        option,
        clipPath: count === 1 ? "none" : `polygon(${points.join(",")})`,
        left: `${50 + radius * Math.sin(angle)}%`,
        top: `${50 - radius * Math.cos(angle)}%`,
      };
    });
}

/** Stay just above the source, flipping below it near the top of the board. */
export function manaWheelPosition(
  source: Pick<DOMRect, "left" | "top" | "width" | "height"> | null,
  width: number,
  height: number,
) {
  const size = width <= 640
    ? Math.max(120, Math.min(174, width * 0.4, height * 0.31))
    : Math.max(120, Math.min(144, height * 0.17));
  const inset = size / 2 + 8;
  const x = source ? source.left + source.width / 2 : width / 2;
  // A phone often has open space beside the land. Prefer that to covering
  // its creature row, with enough room for the full touch target.
  if (source && width <= 640) {
    const right = source.left + source.width + 6 + size / 2;
    const left = source.left - 6 - size / 2;
    const side = right <= width - inset ? right : left >= inset ? left : null;
    const middle = source.top + source.height / 2;
    if (side !== null && middle >= inset + 106 && middle <= height - inset)
      return { width: size, height: size, left: side, top: middle };
  }
  const offset = size / 2 + 5;
  const y = source
    ? source.top - offset < inset
      ? source.top + source.height + offset
      : source.top - offset
    : height / 2;
  return {
    width: size,
    height: size,
    left: Math.max(inset, Math.min(width - inset, x)),
    top: Math.max(inset, Math.min(height - inset, y)),
  };
}
