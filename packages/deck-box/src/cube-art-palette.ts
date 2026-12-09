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
 * ratio fills the 2:1 panoramic lid wrap cleanly without stretching.
 */
export function computeCoverCropRect(
  sourceWidth: number,
  sourceHeight: number,
  targetWidth: number,
  targetHeight: number,
): CoverCropRect {
  if (
    sourceWidth <= 0 ||
    sourceHeight <= 0 ||
    targetWidth <= 0 ||
    targetHeight <= 0
  ) {
    return { sx: 0, sy: 0, sw: Math.max(0, sourceWidth), sh: Math.max(0, sourceHeight) };
  }
  const sourceAspect = sourceWidth / sourceHeight;
  const targetAspect = targetWidth / targetHeight;
  if (sourceAspect > targetAspect) {
    const sw = sourceHeight * targetAspect;
    return {
      sx: (sourceWidth - sw) * 0.5,
      sy: 0,
      sw,
      sh: sourceHeight,
    };
  }
  const sh = sourceWidth / targetAspect;
  // Bias slightly upward (38% from top) so character portraits/faces stay centered in panoramic crops.
  const sy = (sourceHeight - sh) * 0.38;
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
 * Downsamples a showcase card image to 96x48 and extracts its metallic trim palette.
 */
export function extractArtPalette(
  image: CanvasImageSource,
): CubeArtPalette {
  const sampleCanvas = document.createElement("canvas");
  sampleCanvas.width = 96;
  sampleCanvas.height = 48;
  const ctx = sampleCanvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) {
    const gold = new THREE.Color(CLASSIC_GOLD_COLOR);
    return { sampled: gold.clone(), complementary: gold.clone(), gold };
  }
  ctx.drawImage(image, 0, 0, 96, 48);
  const data = ctx.getImageData(0, 0, 96, 48).data;
  return extractArtPaletteFromPixels(data);
}

/**
 * Composites a 2:1 panoramic showcase artwork texture (`1024x512`) with a crisp
 * double hairline collector border in the active metallic trim color.
 *
 * Sets `flipY = false` and `SRGBColorSpace` for glTF UV compatibility.
 */
export function createShowcaseLidTexture(
  image: CanvasImageSource,
  sourceWidth: number,
  sourceHeight: number,
  accentColor: THREE.Color,
): THREE.CanvasTexture {
  const width = 1024;
  const height = 512;
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  if (ctx) {
    const crop = computeCoverCropRect(sourceWidth, sourceHeight, width, height);
    ctx.drawImage(
      image,
      crop.sx,
      crop.sy,
      crop.sw,
      crop.sh,
      0,
      0,
      width,
      height,
    );
    const hexCss = `#${accentColor.getHexString()}`;
    ctx.strokeStyle = hexCss;
    ctx.lineWidth = 4;
    ctx.strokeRect(13, 13, width - 26, height - 26);
    ctx.globalAlpha = 0.65;
    ctx.lineWidth = 1.5;
    ctx.strokeRect(20, 20, width - 40, height - 40);
    ctx.globalAlpha = 1;
  }

  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.flipY = false;
  texture.anisotropy = 8;
  texture.needsUpdate = true;
  return texture;
}
