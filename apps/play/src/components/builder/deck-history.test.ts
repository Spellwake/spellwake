import { expect, test } from "bun:test";
import { deckHistory } from "./use-deck-history";
import type { DeckDraft } from "../../decks/deck-sources";
const draft: DeckDraft = {
  name: "Before",
  lines: [],
  faceCard: null,
  formatId: "test",
  appearance: null,
};

test("undo and redo keep a bulk edit atomic and a new edit invalidates redo", () => {
  const change: DeckDraft = {
    ...draft,
    name: "After",
    lines: [
      { id: "1", name: "Shock", quantity: "2", section: "sideboard" },
      { id: "2", name: "Island", quantity: "1", section: "sideboard" },
    ],
  };
  const first = deckHistory(
    { past: [], draft, future: [] },
    { kind: "edit", change },
  );
  const back = deckHistory(first, { kind: "undo" });
  expect(back.draft).toBe(draft);
  expect(deckHistory(back, { kind: "redo" }).draft).toBe(change);
  const fork = deckHistory(back, {
    kind: "edit",
    change: (d) => ({ ...d, name: "Another" }),
  });
  expect(fork.future).toHaveLength(0);
  expect(deckHistory(fork, { kind: "edit", change: (d) => ({ ...d }) })).toBe(
    fork,
  );
});
test("history is bounded and inventory reconciliation clears stale states", () => {
  let h = deckHistory({ past: [], draft, future: [] }, { kind: "undo" });
  for (let i = 0; i < 60; i++)
    h = deckHistory(h, { kind: "edit", change: { ...draft, name: String(i) } });
  expect(h.past).toHaveLength(50);
  expect(deckHistory(h, { kind: "reconcile", change: draft })).toEqual({
    past: [],
    draft,
    future: [],
  });
});

test("changing only the custom revision is undoable with the same base format", () => {
  const history = deckHistory(
    { past: [], draft, future: [] },
    { kind: "edit", change: { ...draft, poolId: "revision" } },
  );
  const back = deckHistory(history, { kind: "undo" });
  expect(back.draft.poolId).toBeUndefined();
  expect(deckHistory(back, { kind: "redo" }).draft.poolId).toBe("revision");
});
