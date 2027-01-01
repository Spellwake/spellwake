const order = "WUBRGC";

export type ManaSector<T extends { symbol: string }> = {
  option: T;
  /** SVG path (in 0..200 viewBox coordinates) for this wedge. */
  path: string;
  /** Centroid X in 0..200 viewBox coordinates for the mana symbol. */
  iconX: number;
  /** Centroid Y in 0..200 viewBox coordinates for the mana symbol. */
  iconY: number;
  /** Divider seam endpoint X on the outer circumference (for crisp slice edges). */
  seamX: number;
  /** Divider seam endpoint Y on the outer circumference. */
  seamY: number;
};

const CX = 100;
const CY = 100;
const OUTER_R = 94;
const INNER_R = 30;

function round(n: number): number {
  return Math.round(n * 100) / 100;
}

function polar(radius: number, angle: number): [number, number] {
  return [round(CX + radius * Math.sin(angle)), round(CY - radius * Math.cos(angle))];
}

function annularSectorPath(startAngle: number, endAngle: number): string {
  const [ox1, oy1] = polar(OUTER_R, startAngle);
  const [ox2, oy2] = polar(OUTER_R, endAngle);
  const [ix2, iy2] = polar(INNER_R, endAngle);
  const [ix1, iy1] = polar(INNER_R, startAngle);
  const largeArc = endAngle - startAngle > Math.PI ? 1 : 0;
  return [
    `M ${ox1} ${oy1}`,
    `A ${OUTER_R} ${OUTER_R} 0 ${largeArc} 1 ${ox2} ${oy2}`,
    `L ${ix2} ${iy2}`,
    `A ${INNER_R} ${INNER_R} 0 ${largeArc} 0 ${ix1} ${iy1}`,
    "Z",
  ].join(" ");
}

/**
 * Keep the server handle with its color while arranging keyboard and pointer
 * choices in canonical WUBRGC order. A pair splits vertically (left/right);
 * 3+ colors start at noon. Pure SVG arc sectors guarantee zero CSS clip-path
 * quadrant clipping in Chromium/WebKit.
 */
export function manaSectors<T extends { symbol: string }>(
  options: readonly T[],
): ManaSector<T>[] {
  const count = options.length;
  if (count === 0) return [];
  const sorted = [...options].sort(
    (a, b) => order.indexOf(a.symbol) - order.indexOf(b.symbol),
  );
  if (count === 1) {
    return [
      {
        option: sorted[0]!,
        path: `M ${CX} ${CY - OUTER_R} A ${OUTER_R} ${OUTER_R} 0 1 1 ${CX} ${CY + OUTER_R} A ${OUTER_R} ${OUTER_R} 0 1 1 ${CX} ${CY - OUTER_R} Z`,
        iconX: CX,
        iconY: CY,
        seamX: CX,
        seamY: CY - OUTER_R,
      },
    ];
  }
  const turn = (2 * Math.PI) / count;
  const iconRadius = count === 2 ? 60 : count === 3 ? 62 : 63;
  return sorted.map((option, index) => {
    // Pair splits vertically along the center axis (left = index 0, right = index 1).
    // 3+ colors center slice 0 at 12 o'clock (angle = 0).
    const midAngle = count === 2 ? (index === 0 ? -Math.PI / 2 : Math.PI / 2) : index * turn;
    const startAngle = midAngle - turn / 2;
    const endAngle = midAngle + turn / 2;
    const [iconX, iconY] = polar(iconRadius, midAngle);
    const [seamX, seamY] = polar(OUTER_R, startAngle);
    return {
      option,
      path: annularSectorPath(startAngle, endAngle),
      iconX,
      iconY,
      seamX,
      seamY,
    };
  });
}

/** Stay just above the source, flipping below it near the top of the board. */
export function manaWheelPosition(
  source: Pick<DOMRect, "left" | "top" | "width" | "height"> | null,
  width: number,
  height: number,
) {
  const size =
    width <= 640
      ? Math.max(124, Math.min(176, width * 0.4, height * 0.31))
      : Math.max(132, Math.min(152, height * 0.175));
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
  const offset = size / 2 + 8;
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
