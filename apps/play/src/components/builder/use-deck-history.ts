import { useReducer, type SetStateAction } from "react";
import type { DeckDraft } from "../../decks/deck-sources";

type History = { past: DeckDraft[]; draft: DeckDraft; future: DeckDraft[] };
type Edit =
  | { kind: "edit" | "reconcile"; change: SetStateAction<DeckDraft> }
  | { kind: "undo" }
  | { kind: "redo" };

export function deckHistory(history: History, action: Edit): History {
  const { past, draft, future } = history;
  if (action.kind === "undo") {
    const prev = past.at(-1);
    return prev
      ? { past: past.slice(0, -1), draft: prev, future: [draft, ...future] }
      : history;
  }
  if (action.kind === "redo") {
    const next = future[0];
    return next
      ? { past: [...past, draft], draft: next, future: future.slice(1) }
      : history;
  }
  const next =
    typeof action.change === "function" ? action.change(draft) : action.change;
  if (action.kind === "reconcile") return { draft: next, past: [], future: [] };
  if (Object.is(next, draft) || JSON.stringify(next) === JSON.stringify(draft))
    return history;
  return { draft: next, past: [...past.slice(-49), draft], future: [] };
}

export function useDeckHistory(initial: DeckDraft) {
  const [history, dispatch] = useReducer(deckHistory, {
    past: [],
    draft: initial,
    future: [],
  });
  return {
    draft: history.draft,
    setDraft: (change: SetStateAction<DeckDraft>) =>
      dispatch({ kind: "edit", change }),
    reconcile: (change: SetStateAction<DeckDraft>) =>
      dispatch({ kind: "reconcile", change }),
    canUndo: history.past.length > 0,
    canRedo: history.future.length > 0,
    travel: (kind: "undo" | "redo") => dispatch({ kind }),
  };
}
