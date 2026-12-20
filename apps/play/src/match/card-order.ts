/** Move one card in insertion order. Never mutate the engine's list. */
export function moved<T>(items: readonly T[], from: number, to: number): T[] {
  const next = [...items];
  if (!Number.isInteger(from) || !Number.isInteger(to) ||
      from < 0 || from >= next.length || to < 0 || to >= next.length)
    return next;
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/** Fixed slots prevent the displaced card from moving its own drop boundary. */
export function cardInsertion<T extends { key: string; x: number; y: number }>(
  slots: readonly T[],
  key: string,
  x: number,
  y?: number,
) {
  const from = slots.findIndex((slot) => slot.key === key);
  if (from < 0 || slots.length < 2) return null;
  let to = from;
  let nearest = Infinity;
  for (const [index, slot] of slots.entries()) {
    const distance = (slot.x - x) ** 2 + (y === undefined ? 0 : (slot.y - y) ** 2);
    if (distance < nearest) {
      nearest = distance;
      to = index;
    }
  }
  if (from === to) return null;
  const positions = new Map<string, T>();
  for (const [index, item] of moved(slots, from, to).entries()) {
    if (slots[index] !== item) positions.set(item.key, slots[index]!);
  }
  return { from, to, positions };
}

/** A filtered or unsorted search result presents only some of the selected
 * cards. Use their declared positions, never their DOM indices, to reorder. */
export function orderedCardInsertion<T extends { key: string; x: number; y: number }>(
  slots: readonly T[],
  key: string,
  x: number,
  y: number,
) {
  const next = cardInsertion(slots, key, x, y);
  if (!next) return null;
  const from = Number(key);
  const to = Number(slots[next.to]!.key);
  const sequential = slots.every((slot, index) => Number(slot.key) === index);
  return {
    to,
    // Ordered piles visibly shift. Fixed search results retain their position
    // and only the selection number changes while dragging.
    positions: sequential ? next.positions : null,
    previewIndex(index: number) {
      if (index === from) return to;
      if (from < index && index <= to) return index - 1;
      if (to <= index && index < from) return index + 1;
      return index;
    },
  };
}
