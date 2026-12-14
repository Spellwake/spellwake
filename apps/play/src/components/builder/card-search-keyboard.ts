import type { BuilderSection } from "../../data/deck-draft";

type SearchKey = Pick<
  KeyboardEvent,
  | "key"
  | "shiftKey"
  | "ctrlKey"
  | "metaKey"
  | "altKey"
  | "isComposing"
  | "repeat"
>;

export function cardSearchAction(
  key: SearchKey,
  activeIndex: number,
  count: number,
): { index: number; destination?: BuilderSection } | null {
  if (!count || key.isComposing || key.altKey) return null;
  if (key.key === "ArrowDown" || key.key === "ArrowUp") {
    const down = key.key === "ArrowDown";
    const start = activeIndex < 0 ? (down ? -1 : 0) : activeIndex;
    return { index: (start + (down ? 1 : -1) + count) % count };
  }
  if (key.key !== "Enter" || key.repeat || activeIndex < 0) return null;
  return {
    index: activeIndex,
    destination:
      key.ctrlKey || key.metaKey
        ? "considering"
        : key.shiftKey
          ? "sideboard"
          : "main",
  };
}
