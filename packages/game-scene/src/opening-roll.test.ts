import { expect, test } from "bun:test";
import * as THREE from "three";
import { createBeveledD20Geometry, d20Height, d20Landing } from "./cosmetic-dice-3d";
import { openingFlight } from "./opening-flight";
import { d20Radius } from "./table-dice-layout";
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

test("the camera arrives before grabbing, cancelling and throwing the viewer's die", () => {
  const roll = new OpeningRoll([
    { diceId: "cream", faces: [17] }, { diceId: "charcoal", faces: [8] },
  ]);
  roll.frame(1440, 810, 24);
  let prompts = 0, calls = 0;
  const sounds: number[][] = [];
  roll.play(() => calls++, () => prompts++, (contact, settle) => sounds.push([contact, settle]));
  roll.update(0, false, false);
  roll.afterDraw();
  expect(prompts).toBe(0);
  expect(roll.input({ kind: "throw" })).toBe(false);
  expect(roll.update(1600, false, false)).toBe(false);
  roll.afterDraw();
  const [mine, other] = dice(roll);
  const rest = mine!.position.clone(), peer = other!.position.clone();
  const drag = { kind: "drag", x: 0.62, y: 0.6 } as const;
  expect(roll.input(drag)).toBe(true);
  roll.update(5700, false, false);
  roll.afterDraw();
  expect(prompts).toBe(1);
  expect(calls).toBe(0);
  expect(mine!.position.x).toBeGreaterThan(0);
  expect(mine!.position.y).toBeGreaterThan(2);
  expect(other!.position.equals(peer)).toBe(true);
  roll.input({ kind: "cancel" });
  roll.update(5800, false, false);
  expect(mine!.position.equals(rest)).toBe(true);
  roll.input(drag);
  expect(roll.input({ kind: "throw", vx: -1.45, vy: -1 })).toBe(true);
  expect(roll.input({ kind: "throw" })).toBe(false);
  expect(sounds).toHaveLength(0);
  roll.update(5900, false, false);
  expect(sounds).toHaveLength(1);
  expect(sounds[0]![0]!).toBeGreaterThan(0);
  expect(sounds[0]![0]!).toBeLessThan(sounds[0]![1]!);
  const start = mine!.position.clone();
  expect(roll.update(6020, false, false)).toBe(true);
  expect(mine!.position.x).toBeLessThan(start.x);
  expect(mine!.position.y).toBeGreaterThan(start.y);
  expect(roll.update(7400, false, false)).toBe(false);
  roll.afterDraw();
  expectFace(mine!, 17);
  expect(roll.settled).toBe(false);
  expect(other!.position.equals(peer)).toBe(true);
  const landing = mine!.position.clone();
  expect(roll.input({ kind: "peer", index: 0 })).toBe(false);
  expect(roll.input({ kind: "peer", index: 1 })).toBe(true);
  expect(roll.input({ kind: "peer", index: 1 })).toBe(false);
  roll.update(7500, false, false);
  roll.update(7800, false, false);
  expect(sounds).toHaveLength(2);
  expect(mine!.position.equals(landing)).toBe(true);
  expect(other!.position.equals(peer)).toBe(false);
  roll.update(8900, false, false);
  roll.afterDraw();
  expectFace(other!, 8);
  expect(calls).toBe(1);
  roll.dispose();
});

test("reduced motion still accepts a click and reveals the final tiebreak immediately", () => {
  const roll = new OpeningRoll(scores);
  const pose = roll.frame(390, 844, 24);
  let prompts = 0, calls = 0;
  roll.play(() => calls++, () => prompts++);
  roll.update(0, true, false);
  roll.afterDraw();
  expect(roll.camera(pose, 24)).toEqual(pose);
  expect(prompts).toBe(1);
  expect(calls).toBe(0);
  roll.input({ kind: "peer", index: 1 });
  roll.input({ kind: "peer", index: 2 });
  roll.update(1, true, false);
  expect(roll.settled).toBe(false);
  expect(roll.input({ kind: "throw" })).toBe(true);
  expect(roll.update(2, true, false)).toBe(false);
  roll.afterDraw();
  expect(calls).toBe(1);
  expectFace(dice(roll)[0]!, 9);
  expectFace(dice(roll)[2]!, 20);
  roll.dispose();
});

test("force controls range, rebound speed and spin without changing the top face", () => {
  const face = d20Landing(17);
  const toss = (speed: number) => openingFlight(
    { x: 0, z: 0 }, 2.3, d20Landing(1), face, speed, 0, 9, 4, [],
  );
  const drop = toss(0), gentle = toss(4), hard = toss(48);
  expect(drop.at(-1)!.x).toBe(0);
  expect(gentle.at(-1)!.x).toBeGreaterThan(1);
  expect(gentle.at(-1)!.x).toBeLessThan(4);
  expect(hard[10]!.x).toBeGreaterThan(gentle[10]!.x * 8);
  expect(hard[10]!.lift).toBeGreaterThan(gentle[10]!.lift);
  expect(hard[10]!.rotation.angleTo(hard[0]!.rotation))
    .toBeGreaterThan(gentle[10]!.rotation.angleTo(gentle[0]!.rotation));
  for (const sign of [-1, 1]) {
    const flight = toss(sign * 48);
    expect(Math.max(...flight.map(p => sign * p.x))).toBeGreaterThan(8.8);
    expect(Math.max(...flight.map(p => Math.abs(p.x)))).toBeLessThanOrEqual(9);
    expect(sign * (flight[30]!.x - flight[29]!.x)).toBeLessThan(0);
    expect(flight.at(-1)!.lift).toBe(0);
    expect(flight.at(-1)!.rotation.angleTo(face)).toBeLessThan(0.001);
  }
});

test("preparation holds until play, tied leaders roll again and notify once after drawing", () => {
  const roll = new OpeningRoll(scores);
  roll.frame(1440, 900, 24);
  expect(roll.matches(structuredClone(scores))).toBe(true);
  expect(roll.update(5000, false, false)).toBe(false);
  let calls = 0;
  roll.play(() => calls++);
  expect(roll.update(6000, false, false)).toBe(true);
  expect(roll.update(8250, false, false)).toBe(true);
  const [a, b, c] = dice(roll);
  const pose = b!.position.clone();
  expectFace(a!, 17);
  expectFace(c!, 17);
  expectFace(b!, 6);
  roll.afterDraw();
  expect(calls).toBe(0);
  roll.update(8850, false, false);
  expect(roll.settled).toBe(false);
  expect(a!.position.y).toBeGreaterThan(1.5);
  expect(c!.position.y).toBeGreaterThan(1.5);
  expect(b!.position.equals(pose)).toBe(true);
  expectFace(b!, 6);
  expect(roll.update(10050, false, false)).toBe(false);
  expect(roll.settled).toBe(true);
  expect(calls).toBe(0);
  expectFace(a!, 9);
  expectFace(c!, 20);
  roll.afterDraw();
  roll.update(10550, false, false);
  roll.afterDraw();
  expect(calls).toBe(1);
  roll.dispose();
});

test("the room approach starts on the first playable frame and holds through a tie", () => {
  const roll = new OpeningRoll(scores);
  const result = roll.frame(1440, 810, 24);
  const poseAt = (time: number) => {
    roll.update(time, false, false);
    return roll.camera(result, 24);
  };
  const wide = poseAt(0);
  expect(wide.distance).toBeGreaterThan(result.distance * 2);
  roll.play(() => {});
  expect(poseAt(5000)).toEqual(wide);
  const mid = poseAt(5800);
  const throwing = poseAt(6450);
  expect(mid.distance).toBeLessThan(wide.distance);
  expect(mid.distance).toBeGreaterThan(throwing.distance);
  expect(throwing.distance).toBeGreaterThan(result.distance);
  expect(poseAt(7500)).toEqual(throwing);
  expect(poseAt(8200).distance).toBeLessThan(throwing.distance);
  expect(poseAt(9000)).toBe(result);
  roll.dispose();
});

test("fast and reduced motion still land on the server result and clearing cancels completion", () => {
  for (const reduced of [true, false]) {
    const roll = new OpeningRoll(scores);
    const result = roll.frame(1440, 810, 24);
    let called = false;
    roll.play(() => { called = true; });
    expect(roll.update(0, reduced, true)).toBe(!reduced);
    expect(roll.camera(result, 24)).toBe(result);
    expect(roll.update(1800, reduced, true)).toBe(false);
    expectFace(dice(roll)[2]!, 20);
    roll.dispose();
    roll.afterDraw();
    expect(called).toBe(false);
  }
});

test("mats enter from beyond the camera edges and the same D20 transfers to its seat", () => {
  const roll = new OpeningRoll(scores.map((score, i) => ({ ...score, seat: { seatId: String(i) } })));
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
  const [mine] = dice(roll);
  const transferred = roll.takeSet("0")!;
  expect(transferred.d20).toBe(mine!);
  expect(roll.takeSet("0")).toBeUndefined();
  expect(mine!.position.y).toBeCloseTo(d20Radius * d20Height(mine!.quaternion) + 0.018);
  roll.dispose();
  transferred.dispose();
});

test("the complete throw fits the frame in duel, multiplayer and portrait views", () => {
  checkFrame(false);
  checkFrame(true);
});

function checkFrame(interactive: boolean) {
  for (const count of [2, 4, 6]) {
    for (const [width, height, fov] of [[1440, 900, 24], [390, 844, 24], [1024, 768, 58], [390, 844, 58]] as const) {
      const roll = new OpeningRoll(Array.from({ length: count }, () => ({ diceId: "cream", faces: [3] })));
      const pose = roll.frame(width, height, fov);
      const far = tablePoint(pose, { width, height }, fov, width / 2, 0).z;
      const near = tablePoint(pose, { width, height }, fov, width / 2, height).z;
      expect(near - far).toBeGreaterThan(count === 2 ? 10 : 12);
      expect(Math.max(Math.abs(near), Math.abs(far))).toBeLessThan(TABLE_DEPTH / 2);
      const camera = new THREE.PerspectiveCamera(fov, width / height, 1.5, 1024);
      roll.play(() => {}, interactive ? () => {
        roll.input({ kind: "drag", x: 0.98, y: 0.95 });
        for (let index = 1; index < count; index++) roll.input({ kind: "peer", index });
      } : undefined);
      let extent = 0;
      for (let t = 0; t <= 2350; t += 25) {
        if (interactive && t === 1100) roll.input({ kind: "throw", vx: -1.5, vy: -1.4 });
        roll.update(t, false, false);
        roll.afterDraw();
        const view = roll.camera(pose, fov);
        if (t === 1375) {
          const top = tablePoint(view, { width, height }, fov, width / 2, 0).z;
          const bottom = tablePoint(view, { width, height }, fov, width / 2, height).z;
          expect(bottom - top).toBeGreaterThan(12);
        }
        camera.position.set(view.x, view.distance * Math.cos(view.pitch), view.z + view.distance * Math.sin(view.pitch));
        camera.lookAt(view.x, 0, view.z);
        camera.updateMatrixWorld();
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
      expect(extent, `${count} dice at ${width}×${height}, fov ${fov}, interactive ${interactive}`).toBeLessThan(1);
      roll.dispose();
    }
  }
}
