import { describe, expect, test } from "bun:test";
import { resolveFanSlots } from "./fan-slots";

describe("resolveFanSlots", () => {
  test("always returns 3 cards for 0 sets using base format art + companion flanks", () => {
    const slots = resolveFanSlots({ sets: [], baseName: "Modern" });
    expect(slots).toHaveLength(3);
    expect(slots[0]).toEqual({
      position: "left",
      kind: "format",
      baseName: "Modern",
      artIndex: 1,
      showSeal: false,
      muted: true,
    });
    expect(slots[1]).toEqual({
      position: "center",
      kind: "format",
      baseName: "Modern",
      artIndex: 0,
      showSeal: true,
      muted: false,
    });
    expect(slots[2]).toEqual({
      position: "right",
      kind: "format",
      baseName: "Modern",
      artIndex: 2,
      showSeal: false,
      muted: true,
    });
  });

  test("features a single set in the center flanked by companion art from that set", () => {
    const slots = resolveFanSlots({ sets: ["THS"], baseName: "Commander" });
    expect(slots).toHaveLength(3);
    expect(slots[0]).toEqual({
      position: "left",
      kind: "set",
      code: "THS",
      artIndex: 1,
      showSeal: false,
      muted: true,
    });
    expect(slots[1]).toEqual({
      position: "center",
      kind: "set",
      code: "THS",
      artIndex: 0,
      showSeal: true,
      muted: false,
    });
    expect(slots[2]).toEqual({
      position: "right",
      kind: "set",
      code: "THS",
      artIndex: 2,
      showSeal: false,
      muted: true,
    });
  });

  test("flanks the base format symmetrically when 2 sets are selected", () => {
    const slots = resolveFanSlots({ sets: ["KTK", "DTK"], baseName: "Modern" });
    expect(slots).toHaveLength(3);
    expect(slots[0]).toEqual({
      position: "left",
      kind: "set",
      code: "KTK",
      artIndex: 0,
      showSeal: true,
      muted: false,
    });
    expect(slots[1]).toEqual({
      position: "center",
      kind: "format",
      baseName: "Modern",
      artIndex: 0,
      showSeal: true,
      muted: false,
    });
    expect(slots[2]).toEqual({
      position: "right",
      kind: "set",
      code: "DTK",
      artIndex: 0,
      showSeal: true,
      muted: false,
    });
  });

  test("shows the 3 most recently selected sets when 3 or more sets are chosen", () => {
    const slots = resolveFanSlots({
      sets: ["LRW", "MOR", "SHM", "THS"],
      baseName: "Commander",
    });
    expect(slots).toHaveLength(3);
    expect(slots.map((s) => (s.kind === "set" ? s.code : null))).toEqual([
      "MOR",
      "SHM",
      "THS",
    ]);
    expect(slots.every((s) => s.showSeal && !s.muted)).toBe(true);
  });
});
