import { expect, test } from "bun:test";
import { battlefieldHoverPose } from "./battlefield-hover";

test("a hovered permanent stays close to its slot and clears the mat", () => {
  for (const restScale of [0.3, 0.56, 1]) {
    const halfDepth = 3.65 / 2;
    const pose = battlefieldHoverPose(restScale, halfDepth, false);
    expect(pose.scale / restScale).toBeGreaterThan(1);
    expect(pose.scale / restScale).toBeLessThanOrEqual(1.1);
    expect(pose.tiltRad).toBeLessThan(0.15);
    expect(pose.liftY).toBeGreaterThan(halfDepth * pose.scale * Math.sin(pose.tiltRad));
    expect(pose.liftY).toBeLessThan(0.4);
  }
  expect(battlefieldHoverPose(0.56, 1.8, true).tiltRad).toBe(0);
});
