import { describe, expect, test } from "bun:test";
import { easePanSpeed, pileEdgePanSpeed } from "./pile-edge-pan";

const at = (x: number, over: Partial<Parameters<typeof pileEdgePanSpeed>[0]> = {}) =>
  pileEdgePanSpeed({
    x, y: 400, width: 1400, top: 200, bottom: 700, scroll: 10, maxScroll: 20, ...over,
  });

describe("pile edge panning", () => {
  test("the middle of the pile never moves on its own", () => {
    expect(at(700)).toBe(0);
    expect(at(260)).toBe(0);
  });
  test("each side moves its own way and speeds up toward the edge", () => {
    expect(at(150)).toBeLessThan(0);
    expect(at(10)).toBeLessThan(at(150));
    expect(at(1250)).toBeGreaterThan(0);
    expect(at(1390)).toBeGreaterThan(at(1250));
    expect(at(1390)).toBeCloseTo(-at(10));
  });
  test("it stops at either end, and short piles stay put", () => {
    expect(at(10, { scroll: 0 })).toBe(0);
    expect(at(1390, { scroll: 20 })).toBe(0);
    expect(at(10, { scroll: 0, maxScroll: 0 })).toBe(0);
  });
  test("corners above and below the fan are quiet", () => {
    expect(at(10, { y: 100 })).toBe(0);
    expect(at(10, { y: 800 })).toBe(0);
  });
  test("speed eases in and settles to a full stop", () => {
    const first = easePanSpeed(0, 10, 1 / 60);
    expect(first).toBeGreaterThan(0);
    expect(first).toBeLessThan(3);
    let speed = 10;
    for (let i = 0; i < 90; i += 1) speed = easePanSpeed(speed, 0, 1 / 60);
    expect(speed).toBe(0);
  });
});
