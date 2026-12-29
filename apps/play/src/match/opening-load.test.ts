import { expect, test } from "bun:test";
import { loadingRows, roomProgress, sharedOpeningReady, watchOpeningProgress } from "./opening-load";

test("a stalled opening retries before the deadline, a loaded room waits for peers", async () => {
  const stalls: number[] = [];
  const cancel = watchOpeningProgress(12, () => stalls.push(12), 10);
  cancel();
  watchOpeningProgress(92, () => stalls.push(92), 10);
  watchOpeningProgress(100, () => stalls.push(100), 10);
  await new Promise((resolve) => setTimeout(resolve, 25));
  expect(stalls).toEqual([92]);
});

test("room transfer alone never marks a player ready", () => {
  expect(roomProgress(NaN, false)).toBe(0);
  expect(roomProgress(-1, false)).toBe(0);
  expect(roomProgress(0.738, false)).toBe(73);
  expect(roomProgress(1, false)).toBe(99);
  expect(roomProgress(0.9, true)).toBe(100);
});

test("only reports for the humans at this table count toward release", () => {
  const seats = ["a", "b", "c"].map((seatId) => ({
    seatId,
    name: null,
    diceId: "d",
    aiTier: seatId === "c" ? "basic" : null,
  }));
  const ready = (progress: Record<string, number>) =>
    sharedOpeningReady(seats, { viewer: "a", progress });
  expect(ready({ a: 100, d: 100 })).toBe(false);
  expect(ready({ a: 100, b: 99 })).toBe(false);
  expect(ready({ a: 99, b: 100 })).toBe(false);
  expect(ready({ a: 100, b: 100 })).toBe(true);
});

test("loading preserves playmat neighbours and turns the table for each viewer", () => {
  const full = ["a", "b", "c", "d", "e", "f"];
  expect(loadingRows([])).toEqual({ far: [], near: [] });
  expect(loadingRows(full.slice(0, 2), "b")).toEqual({
    far: ["a"],
    near: ["b"],
  });
  expect(loadingRows(full.slice(0, 4), "a")).toEqual({
    far: ["b", "c"],
    near: ["a", "d"],
  });
  expect(loadingRows(full, "c")).toEqual({
    far: ["f", "a", "b"],
    near: ["e", "d", "c"],
  });
  for (let count = 2; count <= 6; count++) {
    const ids = full.slice(0, count);
    for (const id of ids) {
      const { far, near } = loadingRows(ids, id);
      expect(near).toContain(id);
      expect([...far, ...near].sort()).toEqual(ids);
    }
  }
});
