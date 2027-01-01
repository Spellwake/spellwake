import { describe, expect, test } from "bun:test";
import {
  SEAT_SEAL_HOVER_PITCH_RAD,
  SEAT_SEAL_HOVER_YAW_RAD,
  SeatSeals3DRig,
} from "./seat-seals-3d";

describe("SeatSeals3DRig hover shift", () => {
  test("eases tabletop 3D seal tilt and normal lift on hover, then settles back to zero", () => {
    const rig = new SeatSeals3DRig({
      glbBaseUrl: "/seals/glb",
      onDirty: () => {},
    });
    rig.sync(
      [{ seatId: "seat-1", cx: 0, cz: 4, mw: 10, mh: 10, isViewer: true }],
      [{ seatId: "seat-1", sealId: "default-unbadged", isViewer: true }],
      false,
    );

    expect(rig.setHoverTilt("seat-1", { x: 1, y: -1 })).toBe(true);
    // Repeated identical coordinates are a no-op
    expect(rig.setHoverTilt("seat-1", { x: 1, y: -1 })).toBe(false);

    // Animate for ~1s toward hover target
    let animating = false;
    for (let i = 0; i < 60; i++) {
      animating = rig.update(i * (1 / 60), false, 1 / 60);
    }
    expect(animating).toBe(false);
    const holder = rig.group.children[0]?.children[0];
    expect(holder).toBeDefined();
    expect(holder!.rotation.y).toBeCloseTo(SEAT_SEAL_HOVER_YAW_RAD, 2);
    expect(holder!.rotation.x).toBeCloseTo(-SEAT_SEAL_HOVER_PITCH_RAD, 2);
    expect(holder!.position.z).toBeGreaterThan(0.1);

    // Release hover -> eases cleanly back to flat resting pose and stops animating
    expect(rig.setHoverTilt("seat-1", null)).toBe(true);
    for (let i = 0; i < 90; i++) {
      animating = rig.update((60 + i) * (1 / 60), false, 1 / 60);
    }
    expect(animating).toBe(false);
    expect(holder!.rotation.x).toBe(0);
    expect(holder!.rotation.y).toBe(0);
    expect(holder!.position.z).toBe(0);

    // Reduced motion keeps the seal completely still
    rig.setHoverTilt("seat-1", { x: 0.8, y: 0.5 });
    expect(rig.update(0, true, 1 / 60)).toBe(false);
    expect(holder!.rotation.x).toBe(0);
    expect(holder!.rotation.y).toBe(0);
    expect(holder!.position.z).toBe(0);

    rig.dispose();
  });
});
