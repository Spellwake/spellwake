import { expect, test } from "bun:test";
import { HAND_LIFT_SECONDS, handLiftAlpha, handPreviewWidth, handPreviewY } from "./hand-preview";
import {
  CARD_MOTION_PROFILES,
  springOmegaForProfile,
  stepCriticallyDampedSpringScalar,
} from "./physical-card";

test("a raised hand stays grounded at the same lip across the fan", () => {
  for (const y of [645, 680, 701]) {
    expect(handPreviewY(y, 720, 252, 80) + 126).toBeCloseTo(720);
  }
  expect(handPreviewY(510, 720, 252, 80)).toBe(510);
  expect(handPreviewY(300, 720, 252, 220) - 126).toBeGreaterThan(220);
});

test("the hand and dragged face share a reading size and respect narrow screens", () => {
  expect(handPreviewWidth(60, 640, 360, 520)).toBeCloseTo(96.97);
  expect(handPreviewWidth(181, 1920, 1080, 1600)).toBeCloseTo(290.91);
  expect(handPreviewWidth(100, 390, 844, 390)).toBeLessThanOrEqual(176);
  expect(handPreviewWidth(100, 800, 650, 151)).toBeLessThanOrEqual(115);
});

test("lifting glides out of the fan at every refresh rate without dragging", () => {
  for (const fps of [30, 60, 120]) {
    let remaining = 1;
    for (let i = 0; i / fps < HAND_LIFT_SECONDS; i++) {
      remaining *= 1 - handLiftAlpha(i / fps, 1 / fps, true);
      const t = (i + 1) / fps;
      if (t < 0.09) expect(remaining).toBeGreaterThan(0.5);
      if (t > 0.3) expect(remaining).toBeLessThan(0.05);
    }
    expect(remaining).toBeCloseTo(0);
  }
  expect(handLiftAlpha(0, 1 / 60, true)).toBeLessThan(0.05);
  // Cards settle back a little faster than they rise.
  expect(handLiftAlpha(0, 0.1, false)).toBeGreaterThan(handLiftAlpha(0, 0.1, true));
});

test("a lifting card grows in step with its travel", () => {
  for (const raised of [true, false]) {
    const omega = springOmegaForProfile(
      raised ? CARD_MOTION_PROFILES.handLift : CARD_MOTION_PROFILES.handReturn,
    );
    let size = 1;
    let travel = { value: 1, velocity: 0 };
    for (let i = 0; i < 24; i++) {
      size *= 1 - handLiftAlpha(i / 60, 1 / 60, raised);
      travel = stepCriticallyDampedSpringScalar(travel.value, 0, travel.velocity, omega, 1 / 60);
      expect(size).toBeCloseTo(travel.value, 6);
    }
  }
});
