import * as THREE from "three";

/**
 * Removes Scryfall JPEG white corner wedges (and PNG transparent corner wedges)
 * from older / larger-radius MTG card scans (Alpha, Beta, Rise of the Eldrazi,
 * etc.) by flood-filling from each outer corner and replacing the wedge with
 * that corner's locally sampled border pigment.
 *
 * Genuinely white-bordered cards (Unlimited, Revised, 4th-9th Edition) are
 * preserved untouched because their mid-edge border samples are also bright
 * near-white.
 */

type Rgb = readonly [number, number, number];

function pixelLuma(r: number, g: number, b: number): number {
  return (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
}

function pixelChroma(r: number, g: number, b: number): number {
  return Math.max(r, g, b) - Math.min(r, g, b);
}

function isNearWhite(r: number, g: number, b: number, lumaMin: number, chromaMax: number): boolean {
  return pixelLuma(r, g, b) >= lumaMin && pixelChroma(r, g, b) <= chromaMax;
}

function samplePatchMean(
  data: Uint8ClampedArray,
  width: number,
  height: number,
  cx: number,
  cy: number,
  radius = 1,
): Rgb {
  let rSum = 0;
  let gSum = 0;
  let bSum = 0;
  let count = 0;
  const x0 = Math.max(0, cx - radius);
  const x1 = Math.min(width - 1, cx + radius);
  const y0 = Math.max(0, cy - radius);
  const y1 = Math.min(height - 1, cy + radius);
  for (let y = y0; y <= y1; y += 1) {
    for (let x = x0; x <= x1; x += 1) {
      const idx = (y * width + x) * 4;
      if ((data[idx + 3] ?? 255) < 200) continue;
      rSum += data[idx] ?? 0;
      gSum += data[idx + 1] ?? 0;
      bSum += data[idx + 2] ?? 0;
      count += 1;
    }
  }
  if (count === 0) return [12, 12, 14];
  return [
    Math.round(rSum / count),
    Math.round(gSum / count),
    Math.round(bSum / count),
  ];
}

type CornerRegion = {
  sx: number;
  sy: number;
  x0: number;
  x1: number;
  y0: number;
  y1: number;
  sampleAX: number;
  sampleAY: number;
  sampleBX: number;
  sampleBY: number;
};

/**
 * Cleans one corner region inside an RGBA buffer (`data` of size `width x height`)
 * using the canonical seed, white-border guard, 4-connected BFS, and 2-pass fringe
 * cleanup. Returns `true` if the corner was modified.
 */
function cleanSingleCornerRegion(
  data: Uint8ClampedArray,
  width: number,
  height: number,
  c: CornerRegion,
): boolean {
  const startIdx = (c.sy * width + c.sx) * 4;
  const sr = data[startIdx] ?? 0;
  const sg = data[startIdx + 1] ?? 0;
  const sb = data[startIdx + 2] ?? 0;
  const sa = data[startIdx + 3] ?? 255;

  const isSeedWedge = sa < 245 || isNearWhite(sr, sg, sb, 0.72, 42);
  if (!isSeedWedge) return false;

  const sampleA = samplePatchMean(data, width, height, c.sampleAX, c.sampleAY);
  const sampleB = samplePatchMean(data, width, height, c.sampleBX, c.sampleBY);
  const aWhite = isNearWhite(sampleA[0], sampleA[1], sampleA[2], 0.78, 38);
  const bWhite = isNearWhite(sampleB[0], sampleB[1], sampleB[2], 0.78, 38);

  // Genuinely white-bordered card (e.g. Unlimited, Revised, 4th-9th Edition):
  // leave opaque white corners intact, only fill transparent PNG cutouts.
  if (aWhite && bWhite && sa >= 245) return false;

  const fill: Rgb =
    aWhite && !bWhite
      ? sampleB
      : bWhite && !aWhite
        ? sampleA
        : [
            Math.round((sampleA[0] + sampleB[0]) * 0.5),
            Math.round((sampleA[1] + sampleB[1]) * 0.5),
            Math.round((sampleA[2] + sampleB[2]) * 0.5),
          ];
  const fillLuma = pixelLuma(fill[0], fill[1], fill[2]);

  const boxW = c.x1 - c.x0 + 1;
  const boxH = c.y1 - c.y0 + 1;
  const mask = new Uint8Array(boxW * boxH);
  const queue = new Int32Array(boxW * boxH);
  let head = 0;
  let tail = 0;

  const localStart = (c.sy - c.y0) * boxW + (c.sx - c.x0);
  mask[localStart] = 1;
  queue[tail++] = localStart;

  while (head < tail) {
    const cur = queue[head++]!;
    const lx = cur % boxW;
    const ly = (cur - lx) / boxW;
    const gx = c.x0 + lx;
    const gy = c.y0 + ly;

    // 4-connected neighbors
    const neighbors = [
      lx > 0 ? cur - 1 : -1,
      lx + 1 < boxW ? cur + 1 : -1,
      ly > 0 ? cur - boxW : -1,
      ly + 1 < boxH ? cur + boxW : -1,
    ];
    for (const n of neighbors) {
      if (n < 0 || mask[n] !== 0) continue;
      const nlx = n % boxW;
      const nly = (n - nlx) / boxW;
      const ngx = c.x0 + nlx;
      const ngy = c.y0 + nly;
      const idx = (ngy * width + ngx) * 4;
      const r = data[idx] ?? 0;
      const g = data[idx + 1] ?? 0;
      const b = data[idx + 2] ?? 0;
      const a = data[idx + 3] ?? 255;
      if (a < 245 || isNearWhite(r, g, b, 0.7, 44)) {
        mask[n] = 1;
        queue[tail++] = n;
      }
    }

    const idx = (gy * width + gx) * 4;
    data[idx] = fill[0];
    data[idx + 1] = fill[1];
    data[idx + 2] = fill[2];
    data[idx + 3] = 255;
  }

  // 2px fringe cleanup along the flood-fill boundary to eliminate gray JPEG
  // anti-aliasing halos between the white wedge and the card border.
  for (let pass = 0; pass < 2; pass += 1) {
    const targetMark = pass + 2;
    const sourceMark = pass + 1;
    for (let ly = 0; ly < boxH; ly += 1) {
      for (let lx = 0; lx < boxW; lx += 1) {
        const cur = ly * boxW + lx;
        if (mask[cur] !== 0) continue;
        const touchesFill =
          (lx > 0 && mask[cur - 1] === sourceMark) ||
          (lx + 1 < boxW && mask[cur + 1] === sourceMark) ||
          (ly > 0 && mask[cur - boxW] === sourceMark) ||
          (ly + 1 < boxH && mask[cur + boxW] === sourceMark);
        if (!touchesFill) continue;
        const gx = c.x0 + lx;
        const gy = c.y0 + ly;
        const idx = (gy * width + gx) * 4;
        const r = data[idx] ?? 0;
        const g = data[idx + 1] ?? 0;
        const b = data[idx + 2] ?? 0;
        const luma = pixelLuma(r, g, b);
        const chroma = pixelChroma(r, g, b);
        if (luma > fillLuma + 0.14 && chroma < 48) {
          mask[cur] = targetMark;
          const blend = pass === 0 ? 1.0 : 0.65;
          data[idx] = Math.round(r * (1 - blend) + fill[0] * blend);
          data[idx + 1] = Math.round(g * (1 - blend) + fill[1] * blend);
          data[idx + 2] = Math.round(b * (1 - blend) + fill[2] * blend);
          data[idx + 3] = 255;
        }
      }
    }
  }

  return true;
}

/**
 * Pure RGBA pixel-buffer implementation of corner wedge cleanup.
 * Mutates `data` in place and returns the number of corners cleaned (0..4).
 */
export function cleanCardCornerWedgesPixels(
  data: Uint8ClampedArray,
  width: number,
  height: number,
): number {
  if (width < 24 || height < 24) return 0;

  const patchW = Math.max(8, Math.min(Math.floor(width * 0.14), Math.round(width * 0.12)));
  const patchH = Math.max(8, Math.min(Math.floor(height * 0.11), Math.round(height * 0.09)));
  const edgeInsetX = Math.max(2, Math.round(width * 0.018));
  const edgeInsetY = Math.max(2, Math.round(height * 0.014));

  const corners: readonly CornerRegion[] = [
    // Top-left
    {
      sx: 0,
      sy: 0,
      x0: 0,
      x1: patchW - 1,
      y0: 0,
      y1: patchH - 1,
      sampleAX: Math.min(width - 2, patchW + 4),
      sampleAY: edgeInsetY,
      sampleBX: edgeInsetX,
      sampleBY: Math.min(height - 2, patchH + 4),
    },
    // Top-right
    {
      sx: width - 1,
      sy: 0,
      x0: width - patchW,
      x1: width - 1,
      y0: 0,
      y1: patchH - 1,
      sampleAX: Math.max(1, width - 1 - patchW - 4),
      sampleAY: edgeInsetY,
      sampleBX: width - 1 - edgeInsetX,
      sampleBY: Math.min(height - 2, patchH + 4),
    },
    // Bottom-left
    {
      sx: 0,
      sy: height - 1,
      x0: 0,
      x1: patchW - 1,
      y0: height - patchH,
      y1: height - 1,
      sampleAX: Math.min(width - 2, patchW + 4),
      sampleAY: height - 1 - edgeInsetY,
      sampleBX: edgeInsetX,
      sampleBY: Math.max(1, height - 1 - patchH - 4),
    },
    // Bottom-right
    {
      sx: width - 1,
      sy: height - 1,
      x0: width - patchW,
      x1: width - 1,
      y0: height - patchH,
      y1: height - 1,
      sampleAX: Math.max(1, width - 1 - patchW - 4),
      sampleAY: height - 1 - edgeInsetY,
      sampleBX: width - 1 - edgeInsetX,
      sampleBY: Math.max(1, height - 1 - patchH - 4),
    },
  ];

  let cleanedCorners = 0;
  for (const c of corners) {
    if (cleanSingleCornerRegion(data, width, height, c)) {
      cleanedCorners += 1;
    }
  }
  return cleanedCorners;
}

/**
 * Cleans white JPEG / transparent PNG corner wedges directly on a 2D canvas
 * containing a drawn Scryfall card image. Reads/writes only the 4 small corner
 * patches (bit-for-bit identical to `cleanCardCornerWedgesPixels`).
 */
export function cleanCardCornerWedges(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
): number {
  if (width < 24 || height < 24) return 0;
  const patchW = Math.max(8, Math.min(Math.floor(width * 0.14), Math.round(width * 0.12)));
  const patchH = Math.max(8, Math.min(Math.floor(height * 0.11), Math.round(height * 0.09)));
  const edgeInsetX = Math.max(2, Math.round(width * 0.018));
  const edgeInsetY = Math.max(2, Math.round(height * 0.014));
  // Extra margin covers the 3x3 border sample patches at (patchW + 4, patchH + 4).
  const readW = Math.min(width, patchW + 8);
  const readH = Math.min(height, patchH + 8);

  const patches: readonly { rx: number; ry: number; region: CornerRegion }[] = [
    {
      rx: 0,
      ry: 0,
      region: {
        sx: 0,
        sy: 0,
        x0: 0,
        x1: patchW - 1,
        y0: 0,
        y1: patchH - 1,
        sampleAX: Math.min(readW - 2, patchW + 4),
        sampleAY: Math.min(readH - 2, edgeInsetY),
        sampleBX: Math.min(readW - 2, edgeInsetX),
        sampleBY: Math.min(readH - 2, patchH + 4),
      },
    },
    {
      rx: width - readW,
      ry: 0,
      region: {
        sx: readW - 1,
        sy: 0,
        x0: readW - patchW,
        x1: readW - 1,
        y0: 0,
        y1: patchH - 1,
        sampleAX: Math.max(1, readW - 1 - patchW - 4),
        sampleAY: Math.min(readH - 2, edgeInsetY),
        sampleBX: Math.max(1, readW - 1 - edgeInsetX),
        sampleBY: Math.min(readH - 2, patchH + 4),
      },
    },
    {
      rx: 0,
      ry: height - readH,
      region: {
        sx: 0,
        sy: readH - 1,
        x0: 0,
        x1: patchW - 1,
        y0: readH - patchH,
        y1: readH - 1,
        sampleAX: Math.min(readW - 2, patchW + 4),
        sampleAY: Math.max(1, readH - 1 - edgeInsetY),
        sampleBX: Math.min(readW - 2, edgeInsetX),
        sampleBY: Math.max(1, readH - 1 - patchH - 4),
      },
    },
    {
      rx: width - readW,
      ry: height - readH,
      region: {
        sx: readW - 1,
        sy: readH - 1,
        x0: readW - patchW,
        x1: readW - 1,
        y0: readH - patchH,
        y1: readH - 1,
        sampleAX: Math.max(1, readW - 1 - patchW - 4),
        sampleAY: Math.max(1, readH - 1 - edgeInsetY),
        sampleBX: Math.max(1, readW - 1 - edgeInsetX),
        sampleBY: Math.max(1, readH - 1 - patchH - 4),
      },
    },
  ];

  let cleanedCorners = 0;
  try {
    for (const p of patches) {
      const imgData = ctx.getImageData(p.rx, p.ry, readW, readH);
      if (cleanSingleCornerRegion(imgData.data, readW, readH, p.region)) {
        ctx.putImageData(imgData, p.rx, p.ry);
        cleanedCorners += 1;
      }
    }
    return cleanedCorners;
  } catch {
    // Tainted cross-origin canvas: leave unchanged rather than throwing.
    return 0;
  }
}

/**
 * Cleans white JPEG / transparent PNG corner wedges on a loaded Three.js
 * card face or card back texture. Returns a replacement `THREE.CanvasTexture`
 * (disposing `rawTex`) if any corners were cleaned, or returns `rawTex` as-is
 * when the image already has clean corners.
 */
export function cleanThreeTextureCorners(rawTex: THREE.Texture): THREE.Texture {
  const img = rawTex.image as HTMLImageElement | ImageBitmap | undefined;
  const imgW =
    img && "naturalWidth" in img
      ? img.naturalWidth || img.width
      : (img?.width ?? 0);
  const imgH =
    img && "naturalHeight" in img
      ? img.naturalHeight || img.height
      : (img?.height ?? 0);
  if (!img || imgW < 24 || imgH < 24) return rawTex;

  const canvas = document.createElement("canvas");
  canvas.width = imgW;
  canvas.height = imgH;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return rawTex;
  ctx.drawImage(img, 0, 0, imgW, imgH);
  if (cleanCardCornerWedges(ctx, imgW, imgH) <= 0) {
    return rawTex;
  }
  rawTex.dispose();
  const cleaned = new THREE.CanvasTexture(canvas);
  cleaned.needsUpdate = true;
  return cleaned;
}
