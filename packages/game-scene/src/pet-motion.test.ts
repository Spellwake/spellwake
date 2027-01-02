import { expect, test } from "bun:test";
import { arc, bump, petActions, ring, slam } from "./pet-motion";

test("action envelopes start and finish at rest so a click never pops", () => {
  for (const t of [-100, 0, 1, 50]) {
    expect(bump(t, 0, 0.3, 1)).toBe(0);
    expect(arc(t, 0, 1)).toBe(0);
  }
  expect(bump(0.3, 0, 0.3, 1)).toBe(1);
  expect(arc(0.5, 0, 1)).toBe(1);
  expect(ring(0.2, 0.2, 30, 8)).toBe(0);
  expect(ring(100, 0.2, 30, 8)).toBeCloseTo(0, 10);
});

test("a strike is still gathering speed when it lands", () => {
  const step = (t: number) => slam(t + 0.01, 0, 1) - slam(t, 0, 1);
  expect(step(0.99)).toBeGreaterThan(step(0.9));
  expect(slam(1, 0, 1)).toBe(1);
  expect(slam(9, 0, 1)).toBe(1);
});

test("every beat is ordered and finishes inside its own action", () => {
  for (const { duration, beats } of Object.values(petActions)) {
    const times: number[] = Object.values(beats);
    expect(times).toEqual(times.toSorted((a, b) => a - b));
    expect(times[0]).toBeGreaterThanOrEqual(0);
    expect(times.at(-1)!).toBeLessThan(duration);
  }
});
