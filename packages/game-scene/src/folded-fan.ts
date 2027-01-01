/**
 * Universal continuous folded-fan geometry shared by every card stack browser
 * in Spellwake (Library, Graveyard, Exile, Command, Hand, and Spell Stack).
 *
 * Readable cards spread cleanly across the center window while overflow cards
 * compress smoothly behind both outer wings without changing card order.
 */

export interface FanPose {
  x: number;
  y: number;
  angle: number;
}

export interface FoldedFanPose extends FanPose {
  depth: number;
  folded: boolean;
}

function arcPoses(
  offsets: readonly number[],
  width: number,
  arc: number,
): FanPose[] {
  const safeArc = Math.max(0.0001, arc);
  const radius = width / (2 * Math.sin(safeArc / 2));
  return offsets.map((offset) => {
    const angle = width > 0 ? (offset / width - 0.5) * safeArc : 0;
    return {
      x: radius * Math.sin(angle),
      y: radius * (Math.cos(angle) - 1),
      angle: -angle,
    };
  });
}

/** Dense piles overlap closely; spacing stays bounded regardless of selection. */
export function compactFanSpan(count: number, span: number): number {
  return count > 12 ? Math.min(span, 1.4) : span;
}

/** Equal card spacing and rotation along a gentle arc, without focus distortion. */
export function compactFan(count: number, span: number): FanPose[] {
  if (count <= 0) return [];
  const arc = count > 12 ? 0.16 : 0.55;
  const width = compactFanSpan(count, span);
  return arcPoses(
    Array.from({ length: count }, (_, index) =>
      count > 1 ? (index / (count - 1)) * width : 0,
    ),
    width,
    arc,
  );
}

/**
 * O(1) folded-fan pose for a single card `index` without allocating an O(N)
 * array for the entire deck or pile.
 */
export function foldedFanAt(
  count: number,
  focus: number,
  index: number,
): FoldedFanPose {
  if (count <= 7) {
    const arc = 0.55;
    const width = Math.max(0, count - 1) * 1.1;
    const safeArc = Math.max(0.0001, arc);
    const radius = width / (2 * Math.sin(safeArc / 2));
    const offset = count > 1 ? (index / (count - 1)) * width : 0;
    const angle = width > 0 ? (offset / width - 0.5) * safeArc : 0;
    return {
      x: radius * Math.sin(angle),
      y: radius * (Math.cos(angle) - 1),
      angle: -angle,
      depth: index,
      folded: false,
    };
  }
  const center = Math.min(count - 4, Math.max(3, focus));
  const first = Math.max(0, Math.ceil(center - 3));
  const last = Math.min(count - 1, Math.floor(center + 3));
  const bank = Math.max(first, count - last - 1);
  const offset = index - center;
  const excess = Math.max(0, Math.abs(offset) - 3);
  const fold = 1 - Math.exp(-excess / 4);
  const side = Math.sign(offset);
  const x = Math.max(-3, Math.min(3, offset)) * 1.1 + side * 0.85 * fold;
  return {
    x,
    y: -x * x * 0.035 + fold * 0.12,
    angle: -Math.atan(x * 0.07) - side * fold * 0.3,
    depth:
      index < first
        ? index
        : index > last
          ? count - 1 - index
          : bank + index - first,
    folded: excess > 0,
  };
}

/**
 * Continuous folded fan: readable cards around `focus`, with overflow folded
 * smoothly into angled wing stacks at either end. Never reorders cards.
 */
export function foldedFan(count: number, focus: number): FoldedFanPose[] {
  if (count <= 0) return [];
  return Array.from({ length: count }, (_, index) =>
    foldedFanAt(count, focus, index),
  );
}
