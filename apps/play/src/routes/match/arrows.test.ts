import { expect, test } from "bun:test";
import { buildCurvedArrow } from "./arrows";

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
