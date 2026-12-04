import { describe, expect, it } from "bun:test";
import { holdRepeatIntervalMs } from "./useHoldRepeat";

describe("holdRepeatIntervalMs", () => {
  it("accelerates smoothly across hold ticks", () => {
    expect(holdRepeatIntervalMs(0)).toBe(90);
    expect(holdRepeatIntervalMs(5)).toBe(90);
    expect(holdRepeatIntervalMs(6)).toBe(50);
    expect(holdRepeatIntervalMs(15)).toBe(50);
    expect(holdRepeatIntervalMs(16)).toBe(28);
    expect(holdRepeatIntervalMs(100)).toBe(28);
  });
});
