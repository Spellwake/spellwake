import { expect, test } from "bun:test";
import { handLiftAlpha, handPreviewWidth, handPreviewY } from "./hand-preview";

test("a raised hand stays grounded at the same lip across the fan", () => {
  for (const y of [645, 680, 701]) {
    expect(handPreviewY(y, 720, 252, 80) + 126).toBeCloseTo(720);
  }
  expect(handPreviewY(510, 720, 252, 80)).toBe(510);
  expect(handPreviewY(300, 720, 252, 220) - 126).toBeGreaterThan(220);
});

test("the hand and dragged face share a reading size and respect narrow screens", () => {
  expect(handPreviewWidth(60, 640, 360, 520)).toBeCloseTo(106.8);
  expect(handPreviewWidth(181, 1920, 1080, 1600)).toBeCloseTo(322.18);
  expect(handPreviewWidth(100, 390, 844, 390)).toBeLessThanOrEqual(176);
  expect(handPreviewWidth(100, 800, 650, 151)).toBeLessThanOrEqual(115);
});

test("lifting starts gently and settles consistently across refresh rates", () => {
  for (const fps of [30, 60, 120]) {
    let remaining = 1;
    for (let i = 0; i / fps < .19; i++) {
      remaining *= 1 - handLiftAlpha(i / fps, 1 / fps, true, false);
      if ((i + 1) / fps < .09) expect(remaining).toBeGreaterThan(.5);
    }
    expect(remaining).toBeCloseTo(0);
  }
  expect(handLiftAlpha(0, 1 / 60, true, false)).toBeLessThan(.04);
  expect(handLiftAlpha(0, .095, true, false)).toBeCloseTo(.5);
  expect(handLiftAlpha(.11, .026, false, false)).toBe(1);
  expect(handLiftAlpha(0, .14, true, true)).toBe(1);
});
