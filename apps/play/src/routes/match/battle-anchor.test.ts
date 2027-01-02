import { expect, test } from "bun:test";
import { landscapeStatAnchor } from "./battle-anchor";

type Point = { x: number; y: number };

/** Mirror the scene's projection: portrait corners from lower left, counterclockwise. */
function projected([c0, c1, c2, c3]: readonly [Point, Point, Point, Point]) {
  const all = [c0, c1, c2, c3];
  const left = Math.min(...all.map(p => p.x)), right = Math.max(...all.map(p => p.x));
  const top = Math.min(...all.map(p => p.y)), bottom = Math.max(...all.map(p => p.y));
  return {
    left, top, width: right - left, height: bottom - top,
    centerX: (left + right) / 2, centerY: (top + bottom) / 2,
    brX: c1.x + (c0.x - c1.x) * 0.055 + (c2.x - c1.x) * 0.025,
    brY: c1.y + (c0.y - c1.y) * 0.055 + (c2.y - c1.y) * 0.025,
    angleDeg: Math.atan2(c1.y - c0.y, c1.x - c0.x) * 180 / Math.PI,
  };
}

/** A sideways battle on a table whose depth lines meet at the horizon point. */
function battleAt(nearLeft: number, horizon = 720, shrink = 0.08) {
  const near = 500, far = 400, width = 150;
  const recede = (x: number) => x + (horizon - x) * shrink;
  const corners = {
    farLeft: { x: recede(nearLeft), y: far }, nearLeft: { x: nearLeft, y: near },
    nearRight: { x: nearLeft + width, y: near }, farRight: { x: recede(nearLeft + width), y: far },
  };
  return { corners, rect: projected([corners.farLeft, corners.nearLeft, corners.nearRight, corners.farRight]) };
}

test("Defense tracks the landscape lower right corner across the table", () => {
  for (const x of [80, 400, 640, 720, 900, 1250]) {
    const { corners: { nearLeft, nearRight, farRight }, rect } = battleAt(x);
    const anchor = landscapeStatAnchor(rect)!;
    expect(anchor.angleDeg).toBe(0);
    expect(anchor.x).toBeCloseTo(
      nearRight.x + (nearLeft.x - nearRight.x) * 0.072 + (farRight.x - nearRight.x) * 0.1, -0.5);
    expect(anchor.y).toBeCloseTo(nearRight.y - 100 * 0.1, 5);
  }
});

test("a tapped battle keeps Defense on its printed corner", () => {
  const rect = projected([{ x: 200, y: 100 }, { x: 100, y: 100 }, { x: 100, y: 240 }, { x: 200, y: 240 }]);
  const anchor = landscapeStatAnchor(rect)!;
  expect(anchor.x).toBeCloseTo(110);
  expect(anchor.y).toBeCloseTo(229.92);
  expect(anchor.angleDeg).toBe(90);
});

test("upright faces and unprojected cards keep the ordinary corner", () => {
  expect(landscapeStatAnchor(projected([{ x: 0, y: 140 }, { x: 100, y: 140 }, { x: 100, y: 0 }, { x: 0, y: 0 }]))).toBeNull();
  expect(landscapeStatAnchor({ left: 0, top: 0, width: 1, height: 1, centerX: 0, centerY: 0 })).toBeNull();
});
