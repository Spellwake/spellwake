import { expect, test } from "bun:test";
import { handPreviewY } from "./hand-preview";

const portrait = { left: 600, top: 565, centerX: 640, centerY: 605, width: 80, height: 80 };
const preview = (x: number) => handPreviewY(x, 554, 212, 296, [portrait], 88);

test("the reading face clears the seal and either column of resources", () => {
  for (const x of [458, 640, 822]) {
    const center = preview(x);
    expect(center + 148).toBeLessThan(portrait.top);
    expect(center - 148).toBeGreaterThan(88);
  }
});

test("unobstructed cards keep their usual lift and distant seats leave the hand alone", () => {
  expect(preview(325)).toBe(554);
  expect(preview(950)).toBe(554);
  expect(handPreviewY(640, 554, 212, 296, [], 88)).toBe(554);
  const opponent = { ...portrait, centerY: 160, top: 120 };
  expect(handPreviewY(640, 554, 212, 296, [opponent], 88)).toBe(554);
});

test("the preview follows the projected seat without moving behind the player bar", () => {
  const shifted = { ...portrait, centerY: 543, top: 503 };
  expect(handPreviewY(640, 554, 212, 296, [shifted], 88)).toBe(preview(640) - 62);
  expect(handPreviewY(640, 554, 212, 296, [shifted], 220) - 148).toBeGreaterThan(220);
});
