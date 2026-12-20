import { useCallback, useState } from "react";

/** Mount in a keyed decision or reset on a new offer. Nothing here undoes
 * a submitted answer or information disclosed when the decision opened. */
export function useDecisionHistory<T>(initial: () => T) {
  const [history, setHistory] = useState(() => [initial()]);
  const change = useCallback((edit: (value: T) => T) => setHistory((before) => {
    const current = before[before.length - 1]!;
    const next = edit(current);
    return current === next ? before : [...before, next];
  }), []);
  const undo = useCallback(() => setHistory((before) =>
    before.length > 1 ? before.slice(0, -1) : before,
  ), []);
  const reset = useCallback((value: T) => setHistory([value]), []);
  const replace = useCallback((edit: (value: T) => T) => setHistory((before) => [
    ...before.slice(0, -1), edit(before[before.length - 1]!),
  ]), []);
  return [
    history[history.length - 1]!, change, history.length > 1 ? undo : null, reset, replace,
  ] as const;
}
