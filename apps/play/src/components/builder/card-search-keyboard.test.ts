import { describe, expect, test } from "bun:test";
import { cardSearchAction } from "./card-search-keyboard";

const enter = {
  key: "Enter",
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  isComposing: false,
  repeat: false,
};

describe("card search shortcuts", () => {
  test("adds the active result to the same destinations as the builder modifiers", () => {
    const action = (flags: Partial<KeyboardEvent>) =>
      cardSearchAction({ ...enter, ...flags }, 2, 4);
    expect(action({})).toEqual({ index: 2, destination: "main" });
    expect(action({ shiftKey: true })).toEqual({
      index: 2,
      destination: "sideboard",
    });
    for (const flags of [
      { ctrlKey: true },
      { metaKey: true },
      { shiftKey: true, ctrlKey: true },
    ]) {
      expect(action(flags)).toEqual({ index: 2, destination: "considering" });
    }
  });

  test("arrows wrap and start at the nearest end without an active result", () => {
    const down = { ...enter, key: "ArrowDown" };
    const up = { ...enter, key: "ArrowUp" };
    expect(cardSearchAction(down, -1, 3)).toEqual({ index: 0 });
    expect(cardSearchAction(up, -1, 3)).toEqual({ index: 2 });
    expect(cardSearchAction(down, 2, 3)).toEqual({ index: 0 });
    expect(cardSearchAction(up, 0, 3)).toEqual({ index: 2 });
    expect(cardSearchAction({ ...down, repeat: true }, 0, 3)).toEqual({
      index: 1,
    });
  });

  test("ignores empty lists, missing targets, composition and held Enter", () => {
    expect(cardSearchAction(enter, 0, 0)).toBeNull();
    expect(cardSearchAction(enter, -1, 2)).toBeNull();
    for (const flags of [
      { isComposing: true },
      { repeat: true },
      { altKey: true },
      { key: "Tab" },
    ]) {
      expect(cardSearchAction({ ...enter, ...flags }, 1, 2)).toBeNull();
    }
  });
});
