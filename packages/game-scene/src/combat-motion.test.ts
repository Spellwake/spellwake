import { expect, test } from "bun:test";
import { strikeDelay, strikePose } from "./combat-motion";

test("a creature lifts, strikes once and returns to the exact table pose", () => {
  expect(strikePose(-.1)).toEqual({ reach: 0, lift: 0 });
  expect(strikePose(.05).reach).toBeLessThan(0);
  expect(strikePose(.16).reach).toBeCloseTo(1);
  expect(strikePose(.16).lift).toBeGreaterThan(.9);
  expect(strikePose(.25).reach).toBeLessThan(.5);
  expect(strikePose(.39)).toEqual({ reach: 0, lift: 0 });
});

test("combat motion overlaps for groups and has a bounded delay for token armies", () => {
  expect(strikeDelay(0, 1)).toBe(0);
  expect(strikeDelay(1, 3)).toBeCloseTo(.19);
  expect(strikeDelay(2, 3)).toBeCloseTo(.38);
  expect(strikeDelay(99, 100)).toBeCloseTo(.45);
});
