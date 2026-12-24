import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  applyPoseToObject,
  computeForegroundPlanePose,
  computeWorldMatrixForSpacePose,
  createCardPose,
  createCardSpaceRig,
  maxMatrixElementDelta,
  reparentCardPreservingWorldPose,
  transferPoseBetweenSpaces,
  type CardCoordinateSpace,
  type CardVelocity,
} from "./coordinate-spaces";

function createTestRig() {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(42, 16 / 9, 0.1, 200);
  camera.position.set(0.75, 14.5, 11.2);
  camera.lookAt(0, 0, -0.5);
  scene.add(camera);
  const rig = createCardSpaceRig({ scene, camera, foregroundDistance: 5.2 });
  // Give the world root a non-trivial offset to test arbitrary parent transforms.
  rig.world.position.set(0.4, 0.02, -0.3);
  rig.world.rotation.set(0, 0.08, 0);
  rig.updateMatrices();
  return { scene, camera, rig };
}

describe("physical-card/coordinate-spaces", () => {
  it("preserves exact world matrix (< 1e-5) across all 6 coordinate space transfers", () => {
    const { rig } = createTestRig();
    const pairs: ReadonlyArray<[CardCoordinateSpace, CardCoordinateSpace]> = [
      ["world", "camera"],
      ["camera", "world"],
      ["world", "foreground"],
      ["foreground", "world"],
      ["camera", "foreground"],
      ["foreground", "camera"],
    ];

    const startPose = createCardPose({
      position: new THREE.Vector3(1.25, 0.4, -2.1),
      quaternion: new THREE.Quaternion().setFromEuler(
        new THREE.Euler(-0.45, 0.32, 0.18, "ZYX"),
      ),
      scale: new THREE.Vector3(1.15, 1.15, 1.0),
    });

    for (const [fromSpace, toSpace] of pairs) {
      const worldBefore = computeWorldMatrixForSpacePose(startPose, fromSpace, rig);
      const transferred = transferPoseBetweenSpaces({
        pose: startPose,
        fromSpace,
        toSpace,
        roots: rig,
      });
      const worldAfter = computeWorldMatrixForSpacePose(
        transferred.pose,
        toSpace,
        rig,
      );
      expect(maxMatrixElementDelta(worldBefore, worldAfter)).toBeLessThan(1e-5);
    }

    rig.dispose();
  });

  it("preserves linear and angular velocity in world frame across space transfers", () => {
    const { rig } = createTestRig();
    const startPose = createCardPose({
      position: new THREE.Vector3(-0.6, 0.2, -3.5),
      quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(0.2, -0.4, 0.1)),
      scale: 1.05,
    });
    const velocity: CardVelocity = {
      linear: new THREE.Vector3(2.4, -1.1, 0.85),
      angular: new THREE.Vector3(0.3, -1.5, 0.7),
      scale: new THREE.Vector3(0.2, 0.2, 0.2),
    };

    const transferred = transferPoseBetweenSpaces({
      pose: startPose,
      velocity,
      fromSpace: "camera",
      toSpace: "world",
      roots: rig,
    });

    // Transform both source and transferred linear velocities into world space and compare.
    const camLinear3 = new THREE.Matrix3().setFromMatrix4(rig.camera.matrixWorld);
    const worldLinear3 = new THREE.Matrix3().setFromMatrix4(rig.world.matrixWorld);
    const vWorldBefore = velocity.linear.clone().applyMatrix3(camLinear3);
    const vWorldAfter = transferred.velocity.linear.clone().applyMatrix3(worldLinear3);
    expect(vWorldBefore.distanceTo(vWorldAfter)).toBeLessThan(1e-5);

    // Compare angular velocities in world orientation frame.
    const camQuat = new THREE.Quaternion();
    const worldQuat = new THREE.Quaternion();
    rig.camera.getWorldQuaternion(camQuat);
    rig.world.getWorldQuaternion(worldQuat);
    const wWorldBefore = velocity.angular.clone().applyQuaternion(camQuat);
    const wWorldAfter = transferred.velocity.angular.clone().applyQuaternion(worldQuat);
    expect(wWorldBefore.distanceTo(wWorldAfter)).toBeLessThan(1e-5);

    rig.dispose();
  });

  it("reparents a live THREE.Group without altering its world transform", () => {
    const { rig } = createTestRig();
    const group = new THREE.Group();
    const pose = createCardPose({
      position: [0.5, -0.8, -3.2],
      quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(0.15, 0.25, -0.35)),
      scale: 1.2,
    });
    rig.camera.add(group);
    applyPoseToObject(group, pose);
    group.updateWorldMatrix(true, false);
    const worldBefore = group.matrixWorld.clone();

    reparentCardPreservingWorldPose(group, "camera", "foreground", rig);
    expect(group.parent).toBe(rig.foreground);
    expect(maxMatrixElementDelta(worldBefore, group.matrixWorld)).toBeLessThan(1e-5);

    reparentCardPreservingWorldPose(group, "foreground", "world", rig);
    expect(group.parent).toBe(rig.world);
    expect(maxMatrixElementDelta(worldBefore, group.matrixWorld)).toBeLessThan(1e-5);

    rig.dispose();
  });

  it("computes foreground plane anchor poses proportional to camera frustum", () => {
    const { camera, rig } = createTestRig();
    const center = computeForegroundPlanePose(camera, rig.foregroundDistance, 0, 0, 0, 1.3);
    const right = computeForegroundPlanePose(camera, rig.foregroundDistance, 0.5, 0.25, 0.2, 1.1);
    expect(center.position.x).toBeCloseTo(0, 6);
    expect(center.position.y).toBeCloseTo(0, 6);
    expect(center.scale.x).toBeCloseTo(1.3, 6);
    expect(right.position.x).toBeGreaterThan(0);
    expect(right.position.y).toBeGreaterThan(0);
    expect(right.position.z).toBeCloseTo(0.2, 6);
    rig.dispose();
  });
});
