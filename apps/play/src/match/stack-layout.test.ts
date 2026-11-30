import { describe, expect, it } from "bun:test";
import { PENDING_STACK_HANDLE, partitionStackEntries } from "./stack-layout";

describe("partitionStackEntries", () => {
  const entries = [
    { handle: "stack-1", sourceObject: "obj-bolt" },
    { handle: "stack-2", sourceObject: "obj-guide" }, // triggered ability (permanent on battlefield)
    { handle: "stack-3", sourceObject: "obj-shock" },
    { handle: "stack-4", sourceObject: null }, // delayed trigger / emblem with no source object
  ] as const;
  const spellHandles = new Set(["obj-bolt", "obj-shock"]);

  it("places spells in front of the viewer and abilities on the side on the viewer's turn", () => {
    const result = partitionStackEntries(entries, spellHandles, true);
    expect(result.front.map((e) => e.handle)).toEqual(["stack-1", "stack-3"]);
    expect(result.side.map((e) => e.handle)).toEqual(["stack-2", "stack-4"]);
  });

  it("places all spells and abilities on the side during an opponent's turn in original stack order", () => {
    const result = partitionStackEntries(entries, spellHandles, false);
    expect(result.front).toEqual([]);
    expect(result.side.map((e) => e.handle)).toEqual([
      "stack-1",
      "stack-2",
      "stack-3",
      "stack-4",
    ]);
  });

  it("routes a pending cast spell in front on viewer turn and on the side on opponent turn", () => {
    const pendingEntries = [
      { handle: PENDING_STACK_HANDLE, sourceObject: "obj-hand-card" },
    ];
    expect(
      partitionStackEntries(pendingEntries, new Set(), true).front,
    ).toHaveLength(1);
    expect(
      partitionStackEntries(pendingEntries, new Set(), false).side,
    ).toHaveLength(1);
  });
});
