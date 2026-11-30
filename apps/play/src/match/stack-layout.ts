/** The pile's name for a spell that is being cast and is not yet on the stack. */
export const PENDING_STACK_HANDLE = "cast:pending";

/**
 * Partition stack entries by turn ownership and kind:
 * - Triggered and activated abilities always stay on the right side.
 * - Spells surface directly in front of the viewer on the viewer's turn,
 *   and on the right side during an opponent's turn.
 */
export function partitionStackEntries<
  T extends { handle: string; sourceObject: string | null },
>(
  entries: readonly T[],
  spellHandles: ReadonlySet<string>,
  isViewerTurn: boolean,
): { front: readonly T[]; side: readonly T[] } {
  if (!isViewerTurn) {
    return { front: [], side: entries };
  }
  const front: T[] = [];
  const side: T[] = [];
  for (const entry of entries) {
    const isSpell =
      entry.handle === PENDING_STACK_HANDLE ||
      (entry.sourceObject !== null && spellHandles.has(entry.sourceObject));
    if (isSpell) front.push(entry);
    else side.push(entry);
  }
  return { front, side };
}
