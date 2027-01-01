import { describe, expect, test } from "bun:test";
import { manaSectors, manaWheelPosition } from "./mana-wheel";

describe("mana wheel geometry", () => {
  test("sorts sectors in canonical WUBRGC order with non-empty SVG arc paths", () => {
    const sectors = manaSectors([
      { symbol: "G", handle: "g" },
      { symbol: "U", handle: "u" },
      { symbol: "W", handle: "w" },
      { symbol: "R", handle: "r" },
      { symbol: "B", handle: "b" },
    ]);
    expect(sectors.map((s) => s.option.symbol)).toEqual(["W", "U", "B", "R", "G"]);
    for (const sector of sectors) {
      expect(sector.path).toContain("A 94 94");
      expect(sector.path).toContain("A 30 30");
      expect(sector.iconX).toBeGreaterThan(20);
      expect(sector.iconX).toBeLessThan(180);
      expect(sector.iconY).toBeGreaterThan(20);
      expect(sector.iconY).toBeLessThan(180);
    }
    // White sits at 12 o'clock, Blue sits in upper-right quadrant
    expect(sectors[0]!.iconX).toBe(100);
    expect(sectors[0]!.iconY).toBeLessThan(60);
    expect(sectors[1]!.iconX).toBeGreaterThan(140);
    expect(sectors[1]!.iconY).toBeLessThan(100);
  });

  test("splits two colors cleanly left and right", () => {
    const sectors = manaSectors([
      { symbol: "U", handle: "u" },
      { symbol: "W", handle: "w" },
    ]);
    expect(sectors.map((s) => s.option.symbol)).toEqual(["W", "U"]);
    expect(sectors[0]!.iconX).toBeLessThan(80);
    expect(sectors[1]!.iconX).toBeGreaterThan(120);
    expect(sectors[0]!.iconY).toBe(100);
    expect(sectors[1]!.iconY).toBe(100);
  });

  test("positions above source and flips below when near top edge", () => {
    const above = manaWheelPosition(
      { left: 600, top: 450, width: 90, height: 120 },
      1440,
      900,
    );
    expect(above.top).toBeLessThan(450);
    const below = manaWheelPosition(
      { left: 600, top: 40, width: 90, height: 120 },
      1440,
      900,
    );
    expect(below.top).toBeGreaterThan(160);
  });
});
