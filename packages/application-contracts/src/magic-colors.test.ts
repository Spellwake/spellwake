import { describe, expect, test } from "bun:test";
import {
  crucibleStarterDeckName,
  formatMagicColorCode,
  foundationsStarterDeckName,
  sortFoundationsHalfColors,
  sortMagicColors,
} from "./magic-colors.ts";

describe("magic-colors canonical WotC pip ordering", () => {
  test("sorts all 10 two-color pairs in official wheel order", () => {
    // Allied pairs
    expect(formatMagicColorCode(["W", "U"])).toBe("WU");
    expect(formatMagicColorCode(["U", "W"])).toBe("WU");
    expect(formatMagicColorCode(["U", "B"])).toBe("UB");
    expect(formatMagicColorCode(["B", "U"])).toBe("UB");
    expect(formatMagicColorCode(["B", "R"])).toBe("BR");
    expect(formatMagicColorCode(["R", "G"])).toBe("RG");
    expect(formatMagicColorCode(["W", "G"])).toBe("GW");
    expect(formatMagicColorCode(["green", "white"])).toBe("GW");

    // Enemy pairs
    expect(formatMagicColorCode(["W", "B"])).toBe("WB");
    expect(formatMagicColorCode(["U", "R"])).toBe("UR");
    expect(formatMagicColorCode(["B", "G"])).toBe("BG");
    expect(formatMagicColorCode(["W", "R"])).toBe("RW");
    expect(formatMagicColorCode(["U", "G"])).toBe("GU");
  });

  test("sorts shards, wedges, 4-color, and 5-color combinations", () => {
    expect(formatMagicColorCode(["G", "W", "U"])).toBe("GWU");
    expect(formatMagicColorCode(["R", "W", "U"])).toBe("URW");
    expect(formatMagicColorCode(["W", "B", "R"])).toBe("RWB");
    expect(formatMagicColorCode(["W", "U", "B", "G"])).toBe("GWUB");
    expect(formatMagicColorCode(["G", "R", "B", "U", "W"])).toBe("WUBRG");
  });

  test("deduplicates and formats Foundations starter deck names", () => {
    expect(sortMagicColors(["black", "blue", "black"])).toEqual(["U", "B"]);
    expect(sortFoundationsHalfColors(["white", "red"])).toEqual([
      "red",
      "white",
    ]);
    expect(foundationsStarterDeckName("black", "blue")).toBe("UB Foundations");
    expect(foundationsStarterDeckName("white", "green")).toBe("GW Foundations");
    expect(foundationsStarterDeckName("white", "red")).toBe("RW Foundations");
    expect(foundationsStarterDeckName("blue", "green")).toBe("GU Foundations");
    expect(crucibleStarterDeckName("black", "blue")).toBe("UB Crucible");
    expect(crucibleStarterDeckName("white", "green")).toBe("GW Crucible");
    expect(crucibleStarterDeckName("white", "red")).toBe("RW Crucible");
    expect(crucibleStarterDeckName("blue", "green")).toBe("GU Crucible");
  });
});
