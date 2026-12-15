import * as THREE from "three";

/** Classic 24k gold trim fallback when a cube has no showcase art or artwork is achromatic. */
export const CLASSIC_GOLD_HEX = "#e3b85a";
export const CLASSIC_GOLD_COLOR = 0xe3b85a;

export type CubeTrimMode = "sampled" | "complementary" | "gold";

export type CubeArtPalette = {
  sampled: THREE.Color;
  complementary: THREE.Color;
  gold: THREE.Color;
};

export type CoverCropRect = {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
};

/**
 * Computes a center-weighted `cover` source rectangle so any card art aspect
 * ratio fills the lid at its physical aspect ratio without stretching.
 */
export function computeCoverCropRect(
  sourceWidth: number,
  sourceHeight: number,
  targetWidth: number,
  targetHeight: number,
  alignment?: number,
): CoverCropRect {
  if (
    sourceWidth <= 0 ||
    sourceHeight <= 0 ||
    targetWidth <= 0 ||
    targetHeight <= 0
  ) {
    return {
      sx: 0,
      sy: 0,
      sw: Math.max(0, sourceWidth),
      sh: Math.max(0, sourceHeight),
    };
  }
  const sourceAspect = sourceWidth / sourceHeight;
  const targetAspect = targetWidth / targetHeight;
  if (sourceAspect > targetAspect) {
    const sw = sourceHeight * targetAspect;
    return {
      sx: (sourceWidth - sw) * (alignment ?? 0.5),
      sy: 0,
      sw,
      sh: sourceHeight,
    };
  }
  const sh = sourceWidth / targetAspect;
  const sy = (sourceHeight - sh) * (alignment ?? 0.38);
  return {
    sx: 0,
    sy,
    sw: sourceWidth,
    sh,
  };
}

/**
 * Samples a vibrant metallic accent and complementary contrast color from a
 * raw RGBA pixel buffer, falling back to classic 24k gold for achromatic inputs.
 */
export function extractArtPaletteFromPixels(
  data: Uint8ClampedArray,
): CubeArtPalette {
  let bestScore = -1;
  let bestRGB: [number, number, number] = [227, 184, 90];
  let sumR = 0;
  let sumG = 0;
  let sumB = 0;
  let count = 0;

  for (let i = 0; i + 3 < data.length; i += 4) {
    const a = data[i + 3] ?? 255;
    if (a < 16) continue;
    const r = data[i] ?? 0;
    const g = data[i + 1] ?? 0;
    const b = data[i + 2] ?? 0;
    sumR += r;
    sumG += g;
    sumB += b;
    count++;

    const mx = Math.max(r, g, b);
    const mn = Math.min(r, g, b);
    const sat = mx > 0 ? (mx - mn) / mx : 0;
    const lum = (r * 0.299 + g * 0.587 + b * 0.114) / 255;
    // Prefer rich, vivid, mid-bright accents that read cleanly as anodized metallic trim.
    const score = sat * sat * (1.0 - Math.abs(lum - 0.58) * 1.4);
    if (score > bestScore && lum > 0.22 && lum < 0.88) {
      bestScore = score;
      bestRGB = [r, g, b];
    }
  }

  const gold = new THREE.Color(CLASSIC_GOLD_COLOR);
  if (count === 0) {
    return {
      sampled: gold.clone(),
      complementary: gold.clone(),
      gold,
    };
  }

  const sampled =
    bestScore > 0.015
      ? new THREE.Color().setRGB(
          bestRGB[0] / 255,
          bestRGB[1] / 255,
          bestRGB[2] / 255,
          THREE.SRGBColorSpace,
        )
      : gold.clone();

  if (bestScore > 0.015) {
    const hsl = { h: 0, s: 0, l: 0 };
    sampled.getHSL(hsl);
    // Lift saturation and lightness slightly so the trim reads as bright anodized foil/metal.
    sampled.setHSL(
      hsl.h,
      Math.min(0.85, Math.max(0.48, hsl.s)),
      Math.min(0.66, Math.max(0.5, hsl.l)),
    );
  }

  const avg = new THREE.Color().setRGB(
    sumR / count / 255,
    sumG / count / 255,
    sumB / count / 255,
    THREE.SRGBColorSpace,
  );
  const avgHsl = { h: 0, s: 0, l: 0 };
  avg.getHSL(avgHsl);
  const complementary = new THREE.Color().setHSL(
    (avgHsl.h + 0.5) % 1.0,
    0.72,
    0.58,
  );

  return { sampled, complementary, gold };
}

/**
 * Choose a crop along the overflowing axis. Integrate local contrast inside each
 * candidate, tapering the outer band so detailed features stay clear of the
 * seam. A gentle prior settles ties in skies and other low-detail images.
 */
export function findArtAlignment(
  pixels: Uint8ClampedArray,
  width: number,
  height: number,
  sourceAspect: number,
  targetAspect = 2,
): number {
  const vertical = sourceAspect <= targetAspect;
  const size = vertical ? height : width;
  const span =
    size *
    (vertical ? sourceAspect / targetAspect : targetAspect / sourceAspect);
  const preferred = vertical ? 0.38 : 0.5;
  if (span < 1 || size - span < 1) return preferred;
  const histogram = new Float32Array(size);
  const luminance = new Float32Array(width * height);
  for (let i = 0; i < luminance.length; i++) {
    luminance[i] =
      (pixels[i * 4] ?? 0) * 0.3 +
      (pixels[i * 4 + 1] ?? 0) * 0.6 +
      (pixels[i * 4 + 2] ?? 0) * 0.1;
  }
  // Score structure in two directions. A bright horizon or a single wing
  // edge should not pull the crop away from smaller details like eyes.
  for (let y = 2; y < height - 2; y++) {
    for (let x = 2; x < width - 2; x++) {
      if ((pixels[(y * width + x) * 4 + 3] ?? 0) < 128) continue;
      let xx = 0,
        xy = 0,
        yy = 0;
      for (let row = y - 1; row <= y + 1; row++) {
        for (let col = x - 1; col <= x + 1; col++) {
          const i = row * width + col;
          const dx = (luminance[i + 1] ?? 0) - (luminance[i - 1] ?? 0);
          const dy = (luminance[i + width] ?? 0) - (luminance[i - width] ?? 0);
          xx += dx * dx;
          xy += dx * dy;
          yy += dy * dy;
        }
      }
      const energy = (xx * yy - xy * xy) / (xx + yy + 1);
      const axis = vertical ? y : x;
      histogram[axis] = (histogram[axis] ?? 0) + energy;
    }
  }
  let best = preferred;
  let bestScore = 0;
  for (let step = 0; step <= 32; step++) {
    const position = step / 32;
    const center = (size - span) * position + span / 2;
    let score = 0;
    for (let i = 0; i < size; i++) {
      const distance = Math.abs(i + 0.5 - center) / (span / 2);
      const weight = Math.max(0, Math.min(1, (1 - distance) * 4));
      score += weight * (1 - 0.35 * distance * distance) * (histogram[i] ?? 0);
    }
    score *= 1 - 0.26 * (1 - span / size) * (position - preferred) ** 2;
    if (score > bestScore) {
      bestScore = score;
      best = position;
    }
  }
  return best;
}

/** Favor a recurring hue over a single bright pixel when dyeing the hide. */
export function leatherDye(pixels: Uint8ClampedArray): THREE.Color {
  let dx = 0,
    dy = 0,
    mass = 0;
  for (let i = 0; i < pixels.length; i += 4) {
    if ((pixels[i + 3] ?? 0) < 128) continue;
    const r = pixels[i] ?? 0,
      g = pixels[i + 1] ?? 0,
      b = pixels[i + 2] ?? 0;
    const chroma = (Math.max(r, g, b) - Math.min(r, g, b)) / 255;
    const angle = Math.atan2(Math.sqrt(3) * (g - b), 2 * r - g - b);
    dx += chroma * chroma * Math.cos(angle);
    dy += chroma * chroma * Math.sin(angle);
    mass += chroma * chroma;
  }
  const hue = Math.atan2(dy, dx) / (Math.PI * 2);
  const strength =
    Math.hypot(dx, dy) / Math.max(mass, (pixels.length / 4) * 0.04, 1);
  if (strength < 0.09) return new THREE.Color(0x383943);
  return new THREE.Color().setHSL(
    hue,
    0.77 * strength,
    0.365,
    THREE.SRGBColorSpace,
  );
}

/** One small readback per selected artwork, independent of the render loop. */
export function analyzeBoxArtwork(
  image: ImageBitmap | HTMLImageElement,
  targetAspect: number,
) {
  const canvas = document.createElement("canvas");
  canvas.width = 112;
  canvas.height = 80;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) throw new Error("Canvas unavailable for box artwork.");
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  const aspect =
    "naturalWidth" in image
      ? image.naturalWidth / image.naturalHeight
      : image.width / image.height;
  const alignment = findArtAlignment(
    pixels,
    canvas.width,
    canvas.height,
    aspect,
    targetAspect,
  );
  return { pixels, alignment };
}

export function sampleCubeArtwork(image: ImageBitmap, targetAspect = 2) {
  const { pixels, alignment } = analyzeBoxArtwork(image, targetAspect);
  return {
    palette: extractArtPaletteFromPixels(pixels),
    dye: leatherDye(pixels),
    alignment,
  };
}
