import { expect, test } from "bun:test";
import {
  arc, blotDrops, blotStrokes, bump, ouroHoop, ouroTaps, petActions, ring, slam, tockTeeth,
} from "./pet-motion";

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

test("Tock turns twelve teeth in three pulls and is home before he holds", () => {
  const { wind, windAgain, windLast, coiled } = petActions.tock.beats;
  expect(tockTeeth).toHaveLength(12);
  expect(tockTeeth).toEqual(tockTeeth.toSorted((a, b) => a - b));
  for (const at of [wind, windAgain, windLast]) expect(tockTeeth).toContain(at);
  expect(tockTeeth.at(-1)!).toBeLessThan(coiled);
});

test("Ouro lies flat before and after his spin, facing the way he started", () => {
  const { kick, edge, tip, flat } = petActions.ouro.beats;
  const turn = Math.PI * 2;
  for (const t of [-100, 0, kick, flat, flat + 1]) {
    const { tilt, swing, roll, lift } = ouroHoop(t);
    expect(tilt).toBeCloseTo(0, 10);
    expect(lift).toBeCloseTo(0, 10);
    const facing = (swing - roll) / turn;
    expect(facing).toBeCloseTo(Math.round(facing), 10);
  }
  expect(ouroHoop(edge).tilt).toBeCloseTo(Math.PI / 2, 10);
  // As he runs down the touches only come closer together, and the last is the clap.
  const gaps = [tip, ...ouroTaps].slice(1).map((t, i) => t - [tip, ...ouroTaps][i]!);
  expect(gaps).toEqual(gaps.toSorted((a, b) => b - a));
  expect(ouroTaps.at(-1)!).toBeCloseTo(flat, 3);
});

test("Blot lifts the pen between strokes, and the rune lights after the last", () => {
  const { dip, lit, melt } = petActions.blot.beats;
  const edges = [dip, ...blotStrokes.flat(), lit, melt, ...blotDrops];
  expect(edges).toEqual(edges.toSorted((a, b) => a - b));
  expect(new Set(edges).size).toBe(edges.length);
});
