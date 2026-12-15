import { expect, test } from "bun:test";
import { foldedFan } from "@spellwake/game-scene";
import { exposedPileCard, pileSlot } from "./pile-layout";

test("overlapping sleeves pick the exposed strip, even near a covered center", () => {
  const poses = foldedFan(91, 3);
  expect(exposedPileCard(poses, 0, 180, 81, 380 - 640, 0)).toBe(1);
  expect(exposedPileCard(poses, 0, 180, 81, 310 - 640, 0)).toBe(0);
  expect(exposedPileCard(poses, 0, 180, 81, 0, -150)).toBeNull();
});

test("all seven readable cards remain reachable at every library position", () => {
  for (const [width, stride] of [
    [180, 81],
    [129, 22],
  ] as const) {
    for (let first = 0; first <= 84; first++) {
      const poses = foldedFan(91, first + 3);
      for (let index = first; index < first + 7; index++) {
        const slot = pileSlot(poses[index]!, 91, width, stride);
        const x = slot.x - (width * slot.scale) / 2 + stride / 2;
        expect(exposedPileCard(poses, first, width, stride, x, slot.y)).toBe(
          index,
        );
      }
    }
  }
});

test("a short pile has no wings and its edge cards stay reachable", () => {
  const poses = foldedFan(3, 3);
  expect(exposedPileCard(poses, 0, 210, 117, -172, 0)).toBe(0);
  expect(exposedPileCard(poses, 0, 210, 117, 0, 0)).toBe(1);
  expect(exposedPileCard(poses, 0, 210, 117, 122, 0)).toBe(2);
});
