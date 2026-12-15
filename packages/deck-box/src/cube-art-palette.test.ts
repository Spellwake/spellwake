import { describe, expect, test } from "bun:test";
import {
  CLASSIC_GOLD_HEX,
  computeCoverCropRect,
  extractArtPaletteFromPixels,
  findArtAlignment,
  leatherDye,
} from "./cube-art-palette";

describe("cube-art-palette", () => {
  test("falls back to classic 24k gold on empty or neutral gray buffers", () => {
    const empty = extractArtPaletteFromPixels(new Uint8ClampedArray(0));
    expect(`#${empty.sampled.getHexString()}`).toBe(CLASSIC_GOLD_HEX);
    expect(`#${empty.gold.getHexString()}`).toBe(CLASSIC_GOLD_HEX);

    const gray = new Uint8ClampedArray(16 * 4);
    for (let i = 0; i < gray.length; i += 4) {
      gray[i] = 128;
      gray[i + 1] = 128;
      gray[i + 2] = 128;
      gray[i + 3] = 255;
    }
    const neutral = extractArtPaletteFromPixels(gray);
    expect(`#${neutral.sampled.getHexString()}`).toBe(CLASSIC_GOLD_HEX);
  });

  test("extracts a lifted vibrant metallic accent from saturated artwork pixels", () => {
    const pixels = new Uint8ClampedArray(8 * 4);
    // Mix muted background pixels with a vivid cyan-blue accent pixel.
    for (let i = 0; i < pixels.length; i += 4) {
      pixels[i] = 24;
      pixels[i + 1] = 30;
      pixels[i + 2] = 38;
      pixels[i + 3] = 255;
    }
    pixels[16] = 28;
    pixels[17] = 172;
    pixels[18] = 235;
    pixels[19] = 255;

    const palette = extractArtPaletteFromPixels(pixels);
    const hsl = { h: 0, s: 0, l: 0 };
    palette.sampled.getHSL(hsl);
    // Cyan-blue hue (~0.52-0.58), lifted metallic saturation & lightness.
    expect(hsl.h).toBeGreaterThan(0.5);
    expect(hsl.h).toBeLessThan(0.62);
    expect(hsl.s).toBeGreaterThanOrEqual(0.479);
    expect(hsl.s).toBeLessThanOrEqual(0.851);
    expect(hsl.l).toBeGreaterThanOrEqual(0.499);
    expect(hsl.l).toBeLessThanOrEqual(0.661);
  });

  test("computes 2:1 cover crop without stretching for both standard art_crop and wide images", () => {
    // Typical Scryfall art_crop (~626x457) cropped vertically into 1024x512 (2:1).
    const standardCrop = computeCoverCropRect(626, 457, 1024, 512);
    expect(standardCrop.sx).toBe(0);
    expect(standardCrop.sw).toBe(626);
    expect(standardCrop.sh).toBeCloseTo(313, 3);
    expect(standardCrop.sy).toBeGreaterThan(0);
    expect(standardCrop.sy + standardCrop.sh).toBeLessThanOrEqual(457);

    // Ultra-wide source (2400x800) cropped horizontally into 1024x512 (2:1).
    const wideCrop = computeCoverCropRect(2400, 800, 1024, 512);
    expect(wideCrop.sy).toBe(0);
    expect(wideCrop.sh).toBe(800);
    expect(wideCrop.sw).toBeCloseTo(1600, 3);
    expect(wideCrop.sx).toBeCloseTo(400, 3);
  });
});

describe("Cube showcase framing", () => {
  const width = 112;
  const height = 80;

  // A bright, isolated subject against a low-detail background.
  function subject(x: number, y: number) {
    const pixels = new Uint8ClampedArray(width * height * 4);
    for (let i = 3; i < pixels.length; i += 4) pixels[i] = 255;
    for (let row = y; row < y + 8; row++) {
      for (let column = x; column < x + 8; column++) {
        pixels.set([255, 255, 255, 255], (row * width + column) * 4);
      }
    }
    return pixels;
  }

  test("frames detail at either end of a portrait or a panorama", () => {
    expect(findArtAlignment(subject(50, 7), width, height, 1)).toBeLessThan(
      0.2,
    );
    expect(findArtAlignment(subject(50, 65), width, height, 1)).toBeGreaterThan(
      0.8,
    );
    expect(findArtAlignment(subject(8, 30), width, height, 4)).toBeLessThan(
      0.2,
    );
    expect(findArtAlignment(subject(96, 30), width, height, 4)).toBeGreaterThan(
      0.8,
    );
    expect(computeCoverCropRect(400, 100, 1024, 512, 1).sx).toBe(200);
    expect(computeCoverCropRect(100, 100, 1024, 512, 0).sy).toBe(0);
  });

  test("a long high-contrast edge does not displace detail on a deck flap", () => {
    const pixels = subject(9, 31);
    for (let row = 0; row < height; row++) {
      for (let col = width - 9; col < width; col++) {
        pixels.set([255, 255, 255, 255], (row * width + col) * 4);
      }
    }
    const aspect = 1.6 / 1.384;
    const alignment = findArtAlignment(
      pixels,
      width,
      height,
      626 / 457,
      aspect,
    );
    const crop = computeCoverCropRect(626, 457, 1.6, 1.384, alignment);
    expect(crop.sx).toBeLessThan(22);
    expect(crop.sw / crop.sh).toBeCloseTo(aspect);
  });

  test("falls back to a stable crop and charcoal for a neutral image", () => {
    const pixels = new Uint8ClampedArray(width * height * 4).fill(255);
    expect(findArtAlignment(pixels, width, height, 1.4)).toBe(0.38);
    expect(findArtAlignment(pixels, width, height, 3)).toBe(0.5);
    expect(leatherDye(pixels).getHex()).toBe(0x383943);
  });

  test("dyes the leather from recurring color and keeps the same trim", () => {
    for (const [r, b] of [
      [185, 32],
      [32, 185],
    ] as const) {
      const pixels = new Uint8ClampedArray(4 * 80);
      for (let i = 0; i < pixels.length; i += 4) pixels.set([r, 30, b, 255], i);
      pixels.set([0, 255, 0, 255], 0);
      const dye = leatherDye(pixels);
      expect(dye.r > dye.b).toBe(r > b);
      expect(dye.g).toBeLessThan(Math.max(dye.r, dye.b));
      expect(extractArtPaletteFromPixels(pixels).gold.getHexString()).toBe(
        CLASSIC_GOLD_HEX.slice(1),
      );
    }
  });
});
