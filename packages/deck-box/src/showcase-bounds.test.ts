import { describe, expect, test } from "bun:test";
import {
  computeShowcaseOrbitBounds,
  SHOWCASE_MAX_PITCH_RAD,
  SHOWCASE_MAX_YAW_RAD,
} from "./box-motion";
import { DEFAULT_BOX_VIEW } from "./box-view";

describe("computeShowcaseOrbitBounds", () => {
  test("clamps yaw and pitch around DEFAULT_BOX_VIEW matching PortraitSeal3D limits", () => {
    const bounds = computeShowcaseOrbitBounds(DEFAULT_BOX_VIEW);
    expect(bounds.maxAzimuthAngle - bounds.baseAzimuth).toBeCloseTo(
      SHOWCASE_MAX_YAW_RAD,
      5,
    );
    expect(bounds.baseAzimuth - bounds.minAzimuthAngle).toBeCloseTo(
      SHOWCASE_MAX_YAW_RAD,
      5,
    );
    expect(bounds.basePolar - bounds.minPolarAngle).toBeCloseTo(
      SHOWCASE_MAX_PITCH_RAD,
      5,
    );
    // Clamped safely above the ground shadow plane (< pi/2)
    expect(bounds.maxPolarAngle).toBeLessThanOrEqual(Math.PI * 0.49 + 1e-6);
    expect(bounds.minPolarAngle).toBeGreaterThanOrEqual(0.25);
  });
});
