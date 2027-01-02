import * as THREE from "three";
import {
  createRimGeometry,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
} from "spellwake-renderer-benchmark/card-geometry";
import { tableInk } from "./table-ink";
import type { GraphicsQuality } from "./graphics";

/** Targeting links stream toward their target when the table can afford it. */
export function usesFlame(
  quality: GraphicsQuality,
  reducedMotion: boolean,
): boolean {
  return !reducedMotion && (quality === "high" || quality === "ultra");
}

const pad = 24;
const width = 168 + 2 * pad;
const height = 234 + 2 * pad;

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
export function cardLight(mode: "command" | "exile" | "light") {
  const scale = 2;
  const canvas = document.createElement("canvas");
  canvas.width = width * scale;
  canvas.height = height * scale;
  const g = canvas.getContext("2d");
  if (!g) throw new Error("Card lighting needs a 2D drawing context");
  g.scale(scale, scale);
  const ink = tableInk(g);
  g.lineJoin = g.lineCap = "round";
  g.globalCompositeOperation = "lighter";
  if (mode === "light") ink.luminousRim(pad, pad);
  else ink.zoneRim(pad, pad, mode);
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace;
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
