import * as THREE from "three";
import type { CoverCropRect } from "./cube-art-palette";

const SIZE = 1024;
const DECK_WIDTH = 1.6;

/**
 * Soft, tileable abrasion for the leather, drawn in code: layered value
 * noise, brighter where the surface has been rubbed. Shared by every box.
 */
let wearCanvas: HTMLCanvasElement | null = null;
export function wearPattern(): HTMLCanvasElement {
  if (wearCanvas) return wearCanvas;
  const size = 512;
  let seed = 0x9e3779b9;
  const random = (): number => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 2 ** 32;
  };
  const octaves = [4, 8, 16, 32, 64, 128].map((cells, index) => ({
    cells,
    weight: 0.55 ** index,
    values: Float32Array.from({ length: cells * cells }, random),
  }));
  const total = octaves.reduce((sum, octave) => sum + octave.weight, 0);
  const ease = (t: number): number => t * t * (3 - 2 * t);
  // The ink mask reads these pixels back on the CPU. Keep the intermediate
  // swatch CPU-backed so that read never drains unrelated WebGL work.
  const context = surface(size, size, { willReadFrequently: true });
  const pixels = context.createImageData(size, size);
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      let value = 0;
      for (const { cells, weight, values } of octaves) {
        const fx = (x / size) * cells;
        const fy = (y / size) * cells;
        const x0 = Math.floor(fx) % cells;
        const y0 = Math.floor(fy) % cells;
        const x1 = (x0 + 1) % cells;
        const y1 = (y0 + 1) % cells;
        const tx = ease(fx - Math.floor(fx));
        const ty = ease(fy - Math.floor(fy));
        const at = (cx: number, cy: number): number =>
          values[cy * cells + cx] ?? 0;
        const top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
        const bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
        value += (top + (bottom - top) * ty) * weight;
      }
      const level = Math.min(1, Math.max(0, (value / total - 0.32) * 1.6));
      const index = (y * size + x) * 4;
      const tone = Math.round((0.22 + level * 0.42) * 255);
      pixels.data[index] = tone;
      pixels.data[index + 1] = tone;
      pixels.data[index + 2] = tone;
      pixels.data[index + 3] = 255;
    }
  }
  context.putImageData(pixels, 0, 0);
  wearCanvas = context.canvas;
  return wearCanvas;
}

export function surface(
  height = SIZE,
  width = SIZE,
  options?: CanvasRenderingContext2DSettings,
): CanvasRenderingContext2D {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d", options);
  if (!context) throw new Error("Canvas textures are unavailable");
  return context;
}

let abrasionMask: CanvasRenderingContext2D | undefined;

export function leatherInkMask() {
  if (abrasionMask) return abrasionMask;
  const wear = wearPattern();
  const inkMask = surface(SIZE, SIZE, { willReadFrequently: true });
  inkMask.drawImage(wear, 0, 0, SIZE, SIZE);
  const inkPixels = inkMask.getImageData(0, 0, SIZE, SIZE);
  for (let i = 0; i < inkPixels.data.length; i += 4) {
    const abrasion = Math.max(
      0,
      Math.min(1, ((inkPixels.data[i] ?? 0) / 255 - 0.2) / 0.4),
    );
    inkPixels.data[i] = 255;
    inkPixels.data[i + 1] = 255;
    inkPixels.data[i + 2] = 255;
    inkPixels.data[i + 3] = Math.round(255 * (0.97 - abrasion * 0.1));
  }
  inkMask.putImageData(inkPixels, 0, 0);

  abrasionMask = inkMask;
  return inkMask;
}

/** Tile a square swatch at the same physical scale on both sizes of case. */
function fillSwatch(
  target: CanvasRenderingContext2D,
  swatch: HTMLCanvasElement,
  tileWidth: number,
) {
  const pattern = target.createPattern(swatch, "repeat");
  if (!pattern) return;
  pattern.setTransform(new DOMMatrix().scale(tileWidth / swatch.width));
  target.fillStyle = pattern;
  target.fillRect(0, 0, target.canvas.width, target.canvas.height);
}

/** Two tiles across the regular deck, proportionally more on a wider case. */
export function paintLeatherGrain(
  target: CanvasRenderingContext2D,
  grain: HTMLCanvasElement,
  width: number,
) {
  target.save();
  target.globalCompositeOperation = "multiply";
  fillSwatch(target, grain, (target.canvas.width * DECK_WIDTH) / (2 * width));
  target.restore();
}

/** Keep the dark, oil-rubbed edge the same width on both flaps. */
export function burnishLeatherSides(
  target: CanvasRenderingContext2D,
  width: number,
) {
  const scale = DECK_WIDTH / width;
  const edge = target.createLinearGradient(0, 0, target.canvas.width, 0);
  edge.addColorStop(0, "rgba(8,5,3,.56)");
  edge.addColorStop(0.055 * scale, "rgba(8,5,3,.24)");
  edge.addColorStop(0.1 * scale, "rgba(8,5,3,0)");
  edge.addColorStop(1 - 0.1 * scale, "rgba(8,5,3,0)");
  edge.addColorStop(1 - 0.055 * scale, "rgba(8,5,3,.24)");
  edge.addColorStop(1, "rgba(8,5,3,.56)");
  target.fillStyle = edge;
  target.fillRect(0, 0, target.canvas.width, target.canvas.height);
}

/**
 * The original deck print. A worn transfer lets the leather show through the
 * ink, fading to bare hide at the fold and stitched edges. Scale the side
 * falloff in physical units so the wider Cube doesn't get a wider border.
 */
export function printOnLeather(
  target: CanvasRenderingContext2D,
  source: ImageBitmap | HTMLImageElement,
  { sx, sy, sw, sh }: CoverCropRect,
  grain: HTMLCanvasElement | null,
  flapWidth: number,
  top = 0,
) {
  const width = target.canvas.width;
  const height = target.canvas.height - top;
  const edgeScale = DECK_WIDTH / flapWidth;
  const applySwatch = (swatch: HTMLCanvasElement) => {
    if (flapWidth === DECK_WIDTH) print.drawImage(swatch, 0, 0, width, height);
    else fillSwatch(print, swatch, width * edgeScale);
  };
  const print = surface(height, width);
  print.filter = "saturate(1.06) contrast(1.05) brightness(1.04)";
  print.drawImage(source, sx, sy, sw, sh, 0, 0, width, height);
  print.filter = "none";
  if (grain) {
    print.globalCompositeOperation = "multiply";
    print.globalAlpha = 0.24;
    applySwatch(grain);
    print.globalAlpha = 1;
  }
  print.globalCompositeOperation = "destination-in";
  applySwatch(leatherInkMask().canvas);
  const vFade = print.createLinearGradient(0, 0, 0, height);
  vFade.addColorStop(0, "rgba(0,0,0,0)");
  vFade.addColorStop(0.05, "rgba(0,0,0,.30)");
  vFade.addColorStop(0.14, "rgba(0,0,0,.91)");
  vFade.addColorStop(0.89, "rgba(0,0,0,.91)");
  vFade.addColorStop(0.955, "rgba(0,0,0,.42)");
  vFade.addColorStop(1, "rgba(0,0,0,.06)");
  print.fillStyle = vFade;
  print.fillRect(0, 0, width, height);
  const hFade = print.createLinearGradient(0, 0, width, 0);
  hFade.addColorStop(0, "rgba(0,0,0,0)");
  hFade.addColorStop(0.05 * edgeScale, "rgba(0,0,0,.08)");
  hFade.addColorStop(0.11 * edgeScale, "rgba(0,0,0,1)");
  hFade.addColorStop(1 - 0.11 * edgeScale, "rgba(0,0,0,1)");
  hFade.addColorStop(1 - 0.05 * edgeScale, "rgba(0,0,0,.08)");
  hFade.addColorStop(1, "rgba(0,0,0,0)");
  print.fillStyle = hFade;
  print.fillRect(0, 0, width, height);

  target.save();
  target.globalCompositeOperation = "multiply";
  target.globalAlpha = 0.14;
  target.drawImage(print.canvas, 0, top);
  target.restore();
  target.drawImage(print.canvas, 0, top);
}

/**
 * Neutral grain from the approved 1K leather maps. Transfer the offline horizon
 * bake using its least-squares fit to luma, roughness and local normal slopes.
 * The fit avoids distributing another texture and runs once per material set.
 */
export function leatherGrain(
  color: HTMLImageElement,
  normal: HTMLImageElement,
  roughness: HTMLImageElement,
): CanvasRenderingContext2D {
  const canvas = document.createElement("canvas");
  const w = (canvas.width = color.naturalWidth);
  const h = (canvas.height = color.naturalHeight);
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) throw new Error("Canvas unavailable for leather grain.");
  function read(image: HTMLImageElement, target: CanvasRenderingContext2D) {
    target.drawImage(image, 0, 0, w, h);
    return target.getImageData(0, 0, w, h);
  }
  const n = read(normal, ctx).data;
  const r = read(roughness, ctx).data;
  const albedo = read(color, ctx);
  const data = albedo.data;
  for (let y = 0; y < h; y++) {
    const up = ((y + h - 1) % h) * w * 4;
    const down = ((y + 1) % h) * w * 4;
    for (let x = 0; x < w; x++) {
      const i = (y * w + x) * 4;
      const left = x ? i - 4 : i + 4 * (w - 1);
      const right = x === w - 1 ? i - 4 * (w - 1) : i + 4;
      const value =
        (data[i] ?? 0) * 0.3 +
        (data[i + 1] ?? 0) * 0.6 +
        (data[i + 2] ?? 0) * 0.1;
      const nx = (n[i] ?? 128) / 127.5 - 1;
      const ny = (n[i + 1] ?? 128) / 127.5 - 1;
      const curve =
        ((n[left] ?? 0) -
          (n[right] ?? 0) +
          (n[down + x * 4 + 1] ?? 0) -
          (n[up + x * 4 + 1] ?? 0)) /
        127.5;
      const visibility =
        1.00026 +
        (0.01012 * value) / 255 -
        (0.00641 * (r[i + 1] ?? 0)) / 255 -
        0.0982 * (nx * nx + ny * ny) -
        0.0229 * curve -
        0.01659 * Math.abs(curve);
      // Match the original hide's soft tonal range. Keep the baked visibility
      // subtle enough that the pores don't compete with printed art.
      data[i] =
        data[i + 1] =
        data[i + 2] =
          178 + value * 0.5 + (visibility - 0.9904) * 60;
    }
  }
  ctx.putImageData(albedo, 0, 0);
  return ctx;
}

/** A pair of soft penumbras keeps the ground shadow clear of the canvas edges. */
export function contactShadow(
  width: number,
  depth: number,
): THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial> {
  const canvas = document.createElement("canvas");
  canvas.width = 384;
  canvas.height = 224;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas unavailable for box shadow.");
  ctx.fillStyle = "#000";
  for (const blur of [4, 17]) {
    ctx.filter = "blur(" + blur + "px)";
    ctx.fillRect(54, 44, 276, 136);
  }
  const mesh = new THREE.Mesh(
    new THREE.PlaneGeometry(width, depth),
    new THREE.MeshBasicMaterial({
      map: new THREE.CanvasTexture(canvas),
      transparent: true,
      opacity: 0.75,
      depthWrite: false,
    }),
  );
  mesh.rotation.x = -Math.PI / 2;
  return mesh;
}
