import { expect, test } from "bun:test";
import { overlayClipBehind } from "./raised-hand";

const permanent = { left: 400, top: 300, width: 100, height: 140 };

test("cuts the raised card out of a permanent's overlay in local coordinates", () => {
  const clip = overlayClipBehind({ left: 440, top: 380, width: 200, height: 280 }, permanent);
  expect(clip.startsWith("polygon(evenodd, ")).toBe(true);
  expect(clip).toContain("40px 80px, 240px 80px, 240px 360px, 40px 360px, 40px 80px");
});

test("leaves permanents clear of the raised card alone", () => {
  expect(overlayClipBehind({ left: 700, top: 380, width: 200, height: 280 }, permanent)).toBe("");
  expect(overlayClipBehind({ left: 400, top: 500, width: 200, height: 280 }, permanent)).toBe("");
});

test("includes badges that hang over the card's edge", () => {
  expect(overlayClipBehind({ left: 510, top: 300, width: 200, height: 280 }, permanent)).not.toBe("");
});
