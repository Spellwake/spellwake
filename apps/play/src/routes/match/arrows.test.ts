import { expect, test } from "bun:test";
import { buildCurvedArrow, resolveAnchorTargetPoint } from "./arrows";

test("player arrows follow the seal and center on the player bar outside the camera", () => {
  const chip = { left: 50, top: 10, width: 110, height: 40, right: 160, bottom: 50 };
  const rects = new Map([["seat:2", chip]]);
  const point = (directional = false) =>
    resolveAnchorTargetPoint(rects, 390, 844, "seat:2", directional);
  expect(point()).toEqual({ x: 105, y: 30 });
  rects.set("seat-board:2", { ...chip, top: 280, bottom: 320 });
  expect(point()).toEqual({ x: 105, y: 300 });
  rects.set("seat-board:2", { ...chip, left: -300, right: -190 });
  expect(point()).toEqual({ x: 105, y: 30 });
  expect(point(true)).toEqual({ x: -245, y: 30 });
});

test("both targeting finishes keep the tip on the pointer and approach it from the source", () => {
  const source = { x: 320, y: 320 };
  expect(buildCurvedArrow(source, { x: 322, y: 318 })).toBeNull();
  for (const target of [
    { x: 320, y: 40 },
    { x: 320, y: 550 },
    { x: 100, y: 320 },
    { x: 440, y: 200 },
  ]) {
    const curve = buildCurvedArrow(source, target);
    if (!curve) throw new Error("missing target curve");
    const [start, , last, end] = curve;
    expect(start).toEqual([source.x, source.y]);
    expect(end).toEqual([target.x, target.y]);
    expect(
      (end[0] - last[0]) * (end[0] - start[0]) +
        (end[1] - last[1]) * (end[1] - start[1]),
    ).toBeGreaterThan(0);
  }
});
