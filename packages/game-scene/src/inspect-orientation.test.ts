import { expect, test } from "bun:test";
import * as THREE from "three";
import { inspectTurnDeg, inspectWidthPx, isBattleFace } from "./inspect-orientation";
import { cardTargetQuaternion } from "./live-match-scene";
import { computePhysicalFlipPose } from "./physical-card";

const siege = { fallback: { typeLine: "Battle — Siege" } };

test("only a printed Battle front reads sideways", () => {
  expect(isBattleFace("Battle — Siege")).toBe(true);
  expect(isBattleFace("Battle — Siege // Creature — Elemental")).toBe(true);
  expect(isBattleFace("Legendary Battle - Siege")).toBe(true);
  expect(isBattleFace("Creature — Elemental // Battle — Siege")).toBe(false);
  expect(isBattleFace("Creature — Battle")).toBe(false);
  expect(isBattleFace("Creature — Human")).toBe(false);
  expect(isBattleFace(undefined)).toBe(false);
  expect(inspectTurnDeg(siege, true, 0)).toBe(0);
  expect(inspectTurnDeg({ landscape: true }, false, 1)).toBe(90);
  expect(inspectTurnDeg({}, false, 0)).toBe(0);
});

test("an inspected Battle is upright on both faces", () => {
  const pose = (flip: number) =>
    computePhysicalFlipPose("back", flip, {
      baseQuaternion: cardTargetQuaternion("hand", false, inspectTurnDeg(siege, false, flip)),
    }).quaternion;
  // The printed title runs bottom to top along the left edge of the scan.
  const title = new THREE.Vector3(0, 1, 0).applyQuaternion(pose(0));
  expect(title.x).toBeCloseTo(1);
  const reverseUp = new THREE.Vector3(0, 1, 0).applyQuaternion(pose(1));
  expect(reverseUp.y).toBeCloseTo(1);
  expect(new THREE.Vector3(0, 0, -1).applyQuaternion(pose(1)).z).toBeCloseTo(1);
});

test("a sideways Battle fits frames measured for portrait cards", () => {
  const ratio = 3.65 / 2.62;
  expect(inspectWidthPx(siege, false, { targetWidthPx: 340, shiftLeftPx: 0 }, 1280)).toBe(340);
  expect(inspectWidthPx(siege, false, { targetWidthPx: 280, shiftLeftPx: 0 }, 390) * ratio)
    .toBeLessThanOrEqual(390 - 32 + 0.01);
  // The details column begins 0.56 card widths plus 18px right of center.
  const beside = inspectWidthPx(siege, false, { targetWidthPx: 340, shiftLeftPx: 130 }, 1280);
  expect((beside * ratio) / 2).toBeLessThan(340 * 0.56 + 18);
  expect(inspectWidthPx({}, false, { targetWidthPx: 280, shiftLeftPx: 0 }, 390)).toBe(280);
});
