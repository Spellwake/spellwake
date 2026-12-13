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
  const size = Math.max(120, Math.min(200, width * 0.34, height * 0.245));
  const inset = size / 2 + 8;
  const x = source ? source.left + source.width / 2 : width / 2;
  const offset = size / 2 - Math.min(18, (source?.height ?? 0) * 0.16);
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
