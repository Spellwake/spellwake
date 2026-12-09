import { describe, expect, test } from "bun:test";
import { cleanCardCornerWedgesPixels } from "./card-corner-cleanup";

function makeCardBuffer(
  w: number,
  h: number,
  borderRgb: [number, number, number],
  cornerRadiusPx: number,
  cornerBg: [number, number, number, number] = [255, 255, 255, 255],
): Uint8ClampedArray {
  const data = new Uint8ClampedArray(w * h * 4);
  for (let y = 0; y < h; y += 1) {
    for (let x = 0; x < w; x += 1) {
      const idx = (y * w + x) * 4;
      // Check if pixel lies outside the rounded rectangle of radius `cornerRadiusPx`.
      const dx =
        x < cornerRadiusPx
          ? cornerRadiusPx - x
          : x >= w - cornerRadiusPx
            ? x - (w - 1 - cornerRadiusPx)
            : 0;
      const dy =
        y < cornerRadiusPx
          ? cornerRadiusPx - y
          : y >= h - cornerRadiusPx
            ? y - (h - 1 - cornerRadiusPx)
            : 0;
      const outsideCorner =
        dx > 0 && dy > 0 && dx * dx + dy * dy > cornerRadiusPx * cornerRadiusPx;
      if (outsideCorner) {
        data[idx] = cornerBg[0];
        data[idx + 1] = cornerBg[1];
        data[idx + 2] = cornerBg[2];
        data[idx + 3] = cornerBg[3];
      } else {
        data[idx] = borderRgb[0];
        data[idx + 1] = borderRgb[1];
        data[idx + 2] = borderRgb[2];
        data[idx + 3] = 255;
      }
    }
  }
  return data;
}

describe("cleanCardCornerWedgesPixels", () => {
  test("replaces large Alpha-style white JPEG corner wedges on black-bordered cards", () => {
    const w = 240;
    const h = 336;
    // Alpha-style ~8% corner radius (20px on 240px wide card)
    const buf = makeCardBuffer(w, h, [14, 14, 16], 20, [255, 255, 255, 255]);
    // Verify extreme top-left corner starts pure white
    expect(buf[0]).toBe(255);

    const cleaned = cleanCardCornerWedgesPixels(buf, w, h);
    expect(cleaned).toBe(4);

    // Extreme corners are now filled with the dark border pigment
    expect(buf[0]).toBeLessThan(25);
    expect(buf[1]).toBeLessThan(25);
    expect(buf[2]).toBeLessThan(25);
    expect(buf[3]).toBe(255);

    // Bottom-right corner is also dark
    const br = ((h - 1) * w + (w - 1)) * 4;
    expect(buf[br]).toBeLessThan(25);
    expect(buf[br + 3]).toBe(255);
  });

  test("preserves genuinely white-bordered cards untouched", () => {
    const w = 240;
    const h = 336;
    const buf = makeCardBuffer(w, h, [238, 234, 224], 14, [255, 255, 255, 255]);
    const cleaned = cleanCardCornerWedgesPixels(buf, w, h);
    expect(cleaned).toBe(0);
    expect(buf[0]).toBe(255);
  });

  test("fills transparent PNG corner cutouts on black-bordered cards", () => {
    const w = 240;
    const h = 336;
    const buf = makeCardBuffer(w, h, [16, 15, 18], 16, [0, 0, 0, 0]);
    const cleaned = cleanCardCornerWedgesPixels(buf, w, h);
    expect(cleaned).toBe(4);
    expect(buf[3]).toBe(255);
    expect(buf[0]).toBeLessThan(25);
  });

  test("does not touch white interior card content disconnected from the corners", () => {
    const w = 240;
    const h = 336;
    const buf = makeCardBuffer(w, h, [14, 14, 16], 16, [255, 255, 255, 255]);
    // Paint a pure-white mana symbol / text pixel inside the card interior
    const interiorIdx = (24 * w + 24) * 4;
    buf[interiorIdx] = 255;
    buf[interiorIdx + 1] = 255;
    buf[interiorIdx + 2] = 255;
    buf[interiorIdx + 3] = 255;

    cleanCardCornerWedgesPixels(buf, w, h);
    expect(buf[interiorIdx]).toBe(255);
    expect(buf[interiorIdx + 1]).toBe(255);
    expect(buf[interiorIdx + 2]).toBe(255);
  });
});
