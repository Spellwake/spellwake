import * as THREE from "three";
import {
  createRimGeometry,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "spellwake-renderer-benchmark/card-geometry";
import { tableInk } from "./table-ink";
import type { GraphicsQuality } from "./graphics";

export function usesFlame(
  quality: GraphicsQuality,
  reducedMotion: boolean,
): boolean {
  return !reducedMotion && (quality === "high" || quality === "ultra");
}

const pad = 24;
const width = 168 + 2 * pad;
const height = 234 + 2 * pad;
const tiles = 6;

// Map the rounded sleeve, including its corners, into the painted falloff.
export function createLightGeometry(curveSegments = 6) {
  const geometry = createRimGeometry(0.35, curveSegments);
  const positions = geometry.getAttribute("position");
  const uv = geometry.getAttribute("uv");
  for (let i = 0; i < positions.count; i++) {
    uv.setXY(
      i,
      0.5 + (positions.getX(i) * 168) / (width * SLEEVE_WIDTH),
      0.5 + (positions.getY(i) * 234) / (height * SLEEVE_HEIGHT),
    );
  }
  return geometry;
}

// Bake once per table. All legal plays share one texture and draw material.
// Animation only changes UV offsets, with no per-frame texture uploads.
export function cardLight(
  mode: "command" | "exile" | "light" | "flame",
) {
  const count = mode === "flame" ? tiles : 1;
  const scale = count === 1 ? 2 : 1;
  const canvas = document.createElement("canvas");
  canvas.width = width * count * scale;
  canvas.height = height * count * scale;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("Card lighting needs a 2D drawing context");
  g.scale(scale, scale);
  const ink = tableInk(g);
  g.lineJoin = g.lineCap = "round";
  g.globalCompositeOperation = "lighter";
  for (let i = 0; i < count * count; i++) {
    g.save();
    g.translate((i % count) * width, Math.floor(i / count) * height);
    g.beginPath();
    g.rect(0, 0, width, height);
    g.clip();
    if (mode === "flame") ink.rim(pad, pad, i / (count * count));
    else if (mode === "light") ink.luminousRim(pad, pad);
    else ink.zoneRim(pad, pad, mode);
    g.restore();
  }
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace;
  map.repeat.set(1 / count, 1 / count);
  const material = new THREE.MeshBasicMaterial({
    map,
    transparent: true,
    depthWrite: false,
    side: THREE.DoubleSide,
    forceSinglePass: true,
    toneMapped: false,
  });
  return { material, map };
}

export function advanceFlame(map: THREE.Texture, now: number) {
  const frame = Math.floor((now * tiles * tiles) / 2000) % (tiles * tiles);
  map.offset.set(
    (frame % tiles) / tiles,
    1 - (Math.floor(frame / tiles) + 1) / tiles,
  );
}
