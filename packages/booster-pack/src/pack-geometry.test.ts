import { describe, expect, test } from "bun:test";
import { PACK, cardGeometry, tearLine, thickness } from "./pack-geometry";

describe("thickness", () => {
  test("is flat in the crimps and at the folds, full across the face", () => {
    expect(thickness(0, PACK.height / 2 - PACK.crimp / 2)).toBeCloseTo(
      PACK.seal,
      9,
    );
    expect(thickness(0, -PACK.height / 2 + PACK.crimp / 2)).toBeCloseTo(
      PACK.seal,
      9,
    );
    expect(thickness(PACK.width / 2, 0)).toBeCloseTo(PACK.seal, 9);
    expect(thickness(0, 0)).toBeCloseTo(PACK.seal + PACK.puff, 9);
  });
});

describe("tear line", () => {
  test("stays between the crimp and the face", () => {
    for (let x = -0.5; x <= 0.5; x += 0.01) {
      expect(tearLine(x)).toBeLessThan(PACK.height / 2 - PACK.crimp);
      expect(tearLine(x)).toBeGreaterThan(PACK.height / 2 - PACK.crimp - 0.1);
    }
  });
});

describe("cardGeometry", () => {
  test("produces finite rounded card vertices", () => {
    const geo = cardGeometry();
    const pos = geo.getAttribute("position");
    expect(pos.count).toBeGreaterThan(10);
    for (let i = 0; i < pos.count; i += 1) {
      expect(Number.isFinite(pos.getX(i))).toBe(true);
      expect(Number.isFinite(pos.getY(i))).toBe(true);
    }
    geo.dispose();
  });
});
