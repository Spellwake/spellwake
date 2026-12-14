import { expect, test } from "bun:test";
import * as THREE from "three";
import { createBeveledD20Geometry, d20Height, d20Landing } from "./cosmetic-dice-3d";
import { OpeningRoll } from "./opening-roll";
import { TABLE_DEPTH } from "./room-table";
import { tablePoint } from "./table-camera";

test("all twenty landings show the correct upright atlas triangle and rest on the opposite face", () => {
  const geometry = createBeveledD20Geometry(1);
  const uv = geometry.getAttribute("uv");
  const position = geometry.getAttribute("position");
  const vertex = (i: number) => new THREE.Vector3().fromBufferAttribute(position, i);
  const numbers = new Set<number>();
  for (let i = 0; i < 60; i += 3) {
    // Each numbered face is a single triangle on the 4x5 atlas.
    const face = 1 + Math.floor(uv.getX(i) * 4) + 4 * Math.floor((1 - uv.getY(i)) * 5);
    numbers.add(face);
    const rotation = d20Landing(face);
    const top = vertex(i).applyQuaternion(rotation);
    const left = vertex(i + 1).applyQuaternion(rotation);
    const right = vertex(i + 2).applyQuaternion(rotation);
    const height = d20Height(rotation);
    expect(top.y).toBeCloseTo(height);
    expect(left.y).toBeCloseTo(height);
    expect(right.y).toBeCloseTo(height);
    expect(top.z).toBeLessThan(left.z);
    expect(left.x).toBeLessThan(right.x);
    let bottom = 0;
    for (let j = 0; j < position.count; j++) {
      bottom = Math.min(bottom, vertex(j).applyQuaternion(rotation).y);
    }
    expect(bottom).toBeCloseTo(-height);
  }
  expect(numbers.size).toBe(20);
  geometry.dispose();
});

const scores = [
  { diceId: "00000000-0000-4000-8000-000000000003", faces: [17, 9] },
  { diceId: "charcoal", faces: [6] },
  { diceId: "store-dice-white-marble", faces: [17, 20] },
];

function dice(roll: OpeningRoll) {
  return roll.group.children.filter((node) => node instanceof THREE.Group);
}

function expectFace(die: THREE.Object3D, face: number) {
  const localNormal = new THREE.Vector3(0, 1, 0).applyQuaternion(d20Landing(face).invert());
  expect(localNormal.applyQuaternion(die.quaternion).y).toBeCloseTo(1);
  expect(die.quaternion.angleTo(d20Landing(face))).toBeLessThan(0.11);
}

test("preparation holds until play, tied leaders roll again and notify once after drawing", () => {
  const roll = new OpeningRoll(scores);
  roll.frame(1440, 900, 24);
  expect(roll.matches(structuredClone(scores))).toBe(true);
  expect(roll.update(5000, false, false)).toBe(false);
  let calls = 0;
  roll.play(() => calls++);
  expect(roll.update(6000, false, false)).toBe(true);
  expect(roll.update(7200, false, false)).toBe(true);
  const [a, b, c] = dice(roll);
  const pose = b!.position.clone();
  expectFace(a!, 17);
  expectFace(c!, 17);
  expectFace(b!, 6);
  roll.afterDraw();
  expect(calls).toBe(0);
  roll.update(7800, false, false);
  expect(roll.settled).toBe(false);
  expect(a!.position.y).toBeGreaterThan(2);
  expect(c!.position.y).toBeGreaterThan(2);
  expect(b!.position.equals(pose)).toBe(true);
  expectFace(b!, 6);
  expect(roll.update(9000, false, false)).toBe(false);
  expect(roll.settled).toBe(true);
  expect(calls).toBe(0);
  expectFace(a!, 9);
  expectFace(c!, 20);
  roll.afterDraw();
  roll.update(9500, false, false);
  roll.afterDraw();
  expect(calls).toBe(1);
  roll.dispose();
});

test("fast and reduced motion still land on the server result and clearing cancels completion", () => {
  for (const reduced of [true, false]) {
    const roll = new OpeningRoll(scores);
    let called = false;
    roll.play(() => { called = true; });
    expect(roll.update(0, reduced, true)).toBe(!reduced);
    expect(roll.update(1800, reduced, true)).toBe(false);
    expectFace(dice(roll)[2]!, 20);
    roll.dispose();
    roll.afterDraw();
    expect(called).toBe(false);
  }
});

test("mats enter from beyond the camera edges while dice stay at their landing points", () => {
  const roll = new OpeningRoll(scores);
  for (const stage of [{ width: 1440, height: 900 }, { width: 390, height: 844 }]) {
    const pose = roll.frame(stage.width, stage.height, 24);
    const top = tablePoint(pose, stage, 24, stage.width / 2, 0).z;
    const bottom = tablePoint(pose, stage, 24, stage.width / 2, stage.height).z;
    expect(roll.matZ(-6.25, 12.1, 0) + 6.05).toBeLessThan(top);
    expect(roll.matZ(6.25, 12.1, 0) - 6.05).toBeGreaterThan(bottom);
    expect(roll.matZ(-6.25, 12.1, 0.6)).toBeCloseTo(-6.25);
    expect(roll.matZ(6.25, 12.1, 1)).toBeCloseTo(6.25);
  }
  roll.update(0, true, false);
  const placement = () => dice(roll).map(({ position: { x, z } }) => [x, z]);
  const resting = placement();
  roll.recede(0.4);
  expect(placement()).toEqual(resting);
  for (const die of dice(roll)) {
    expect(die.position.y - die.scale.y * d20Height(die.quaternion)).toBeGreaterThan(0.078);
  }
  roll.recede(1);
  expect(roll.group.visible).toBe(false);
  roll.dispose();
});

test("the complete throw fits the frame in duel, multiplayer and portrait views", () => {
  for (const count of [2, 4, 6]) {
    for (const [width, height, fov] of [[1440, 900, 24], [390, 844, 24], [1024, 768, 58]] as const) {
      const roll = new OpeningRoll(Array.from({ length: count }, () => ({ diceId: "cream", faces: [3] })));
      const pose = roll.frame(width, height, fov);
      const far = tablePoint(pose, { width, height }, fov, width / 2, 0).z;
      const near = tablePoint(pose, { width, height }, fov, width / 2, height).z;
      expect(near - far).toBeGreaterThan(12);
      expect(Math.max(Math.abs(near), Math.abs(far))).toBeLessThan(TABLE_DEPTH / 2);
      const camera = new THREE.PerspectiveCamera(fov, width / height, 1.5, 1024);
      camera.position.set(0, pose.distance * Math.cos(pose.pitch), pose.z + pose.distance * Math.sin(pose.pitch));
      camera.lookAt(0, 0, pose.z);
      camera.updateMatrixWorld();
      roll.play(() => {});
      let extent = 0;
      for (let t = 0; t <= 1250; t += 25) {
        roll.update(t, false, false);
        for (const die of dice(roll)) {
          const center = die.position.clone().applyMatrix4(camera.matrixWorldInverse);
          const projection = camera.projectionMatrix.elements;
          // Perspective extrema of the circumscribing unit sphere.
          for (const [offset, focal] of [[center.x, projection[0]], [center.y, projection[5]]] as const) {
            const depth = -center.z;
            const edge = (Math.abs(offset) * depth + Math.sqrt(offset ** 2 + depth ** 2 - 1)) /
              (depth ** 2 - 1);
            extent = Math.max(extent, edge * focal);
          }
        }
      }
      expect(extent, `${count} dice at ${width}×${height}`).toBeLessThan(1);
      roll.dispose();
    }
  }
});
