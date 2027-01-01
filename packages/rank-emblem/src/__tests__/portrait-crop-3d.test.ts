import { describe, expect, it } from "bun:test";
import {
  computeCroppedPortraitDrawRect,
  PORTRAIT_3D_CLIP_SCALE,
} from "../PortraitSeal3D";

describe("computeCroppedPortraitDrawRect", () => {
  it("scales centered landscape artwork to match the 2D 61.5% clip aperture", () => {
    const size = 512;
    const iw = 626;
    const ih = 457;
    const rect = computeCroppedPortraitDrawRect(iw, ih, size, {
      x: 0.5,
      y: 0.5,
      scale: 1,
    });
    const expectedH = size * PORTRAIT_3D_CLIP_SCALE;
    const expectedW = expectedH * (iw / ih);
    expect(rect.drawH).toBeCloseTo(expectedH, 4);
    expect(rect.drawW).toBeCloseTo(expectedW, 4);
    expect(rect.dx).toBeCloseTo(size * 0.5 - expectedW * 0.5, 4);
    expect(rect.dy).toBeCloseTo(size * 0.5 - expectedH * 0.5, 4);
  });

  it("clamps pan and zoom identically to 2D coveringCrop without exposing blank canvas", () => {
    const size = 512;
    const rect = computeCroppedPortraitDrawRect(626, 457, size, {
      x: 0,
      y: 1,
      scale: 5, // above MAX_ZOOM (3)
    });
    const expectedH = size * PORTRAIT_3D_CLIP_SCALE * 3;
    expect(rect.drawH).toBeCloseTo(expectedH, 4);
    // Clamped to coveringCrop edges so the full UV [0, size] box stays covered.
    expect(rect.dx).toBeLessThanOrEqual(0);
    expect(rect.dy).toBeLessThanOrEqual(0);
    expect(rect.dx + rect.drawW).toBeGreaterThanOrEqual(size);
    expect(rect.dy + rect.drawH).toBeGreaterThanOrEqual(size);
  });

  it("handles portrait-orientation artwork (aspect < 1) symmetrically", () => {
    const size = 512;
    const iw = 400;
    const ih = 600;
    const rect = computeCroppedPortraitDrawRect(iw, ih, size, {
      x: 0.5,
      y: 0.35,
      scale: 1.5,
    });
    const expectedW = size * PORTRAIT_3D_CLIP_SCALE * 1.5;
    const expectedH = expectedW * (ih / iw);
    expect(rect.drawW).toBeCloseTo(expectedW, 4);
    expect(rect.drawH).toBeCloseTo(expectedH, 4);
    expect(rect.dx).toBeCloseTo(size * 0.5 - 0.5 * expectedW, 4);
    expect(rect.dy).toBeCloseTo(size * 0.5 - 0.35 * expectedH, 4);
  });
});
