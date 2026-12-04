import * as THREE from "three";
import { smoothstep } from "./pack-timeline";

/**
 * The pack's shape, in world units where the wrapper is one unit wide. Its
 * proportions follow the 2D wrapper (238 × 420); the crimp is 5.4% of the
 * height, as drawn there.
 */
export const PACK = (() => {
  const width = 1;
  const height = 420 / 238;
  const crimp = height * 0.054;
  /** How far below the top crimp the wrapper tears. */
  const tearDepth = 0.05;
  return {
    width,
    height,
    crimp,
    /** Where the pillow rises from the flat crimp to full thickness. */
    shoulder: 0.19,
    /** Half the thickness at the fullest point. */
    puff: 0.052,
    /** Front and back stay this far apart in the crimps, so they never fight for depth. */
    seal: 0.0018,
    tearY: height / 2 - crimp - tearDepth,
    /** How far the opened mouth gapes at its centre, per sheet. */
    mouth: 0.085,
  } as const;
})();

/** Cards inside, as a share of the pack's width (a 63 mm card in a 75 mm wrapper). */
export const CARD = (() => {
  const width = PACK.width * 0.84;
  return { width, height: (width * 88) / 63, thickness: 0.0034 } as const;
})();

/** A ragged but repeatable tear: a slow waver plus fine fibres. */
export function tearOffset(x: number): number {
  const slow =
    0.007 * Math.sin(x * 5.3 + 0.7) + 0.004 * Math.sin(x * 11.9 + 2.1);
  const fibre =
    0.0028 * Math.sin(x * 61 + 1.3) +
    0.0018 * Math.sin(x * 137 + 0.4) +
    0.0012 * Math.sin(x * 263 + 5.1);
  return slow + fibre;
}
export const tearLine = (x: number): number => PACK.tearY + tearOffset(x);

export type PackThickness = "slim" | "standard" | "thick";

export const PACK_PUFF_SCALE: Readonly<Record<PackThickness, number>> = {
  slim: 0.42,
  standard: 1.0,
  thick: 1.68,
};

/**
 * Half-thickness of the sealed pillow at (x, y): flat in the crimps, full
 * across the face, and closing to a rounded fold at the sides.
 */
export function thickness(
  x: number,
  y: number,
  puffScale = 1,
): number {
  const u = Math.min(1, Math.abs((2 * x) / PACK.width));
  const across = Math.sqrt(Math.max(0, 1 - u ** 6));
  const fromBottom = y + PACK.height / 2;
  const fromTop = PACK.height / 2 - y;
  const start = PACK.crimp;
  const end = PACK.crimp + PACK.shoulder;
  const along =
    smoothstep(start, end, fromBottom) * smoothstep(start, end, fromTop);
  return PACK.seal + PACK.puff * puffScale * across * along;
}

export type Side = 1 | -1;
export type Region = "body" | "strip";
/** Where a point of the flat print sits once deformed. */
export type Deform = (
  x: number,
  y: number,
  side: Side,
  out: THREE.Vector3,
) => THREE.Vector3;

/** The rest shape: each sheet bowed out by the pillow's thickness. */
export const restShapeFor = (puffScale = 1): Deform =>
  (x, y, side, out) => out.set(x, y, side * thickness(x, y, puffScale));

export const restShape: Deform = restShapeFor(1);

/**
 * A card's outline, with corners rounded like the printed card (the DOM slot
 * rounds 5% by 3.6%), in a unit-width, card-height frame centred on zero.
 */
export function cardGeometry(): THREE.ShapeGeometry {
  const w = CARD.width;
  const h = CARD.height;
  const rx = w * 0.05;
  const ry = h * 0.036;
  const shape = new THREE.Shape();
  shape.moveTo(-w / 2 + rx, -h / 2);
  shape.lineTo(w / 2 - rx, -h / 2);
  shape.quadraticCurveTo(w / 2, -h / 2, w / 2, -h / 2 + ry);
  shape.lineTo(w / 2, h / 2 - ry);
  shape.quadraticCurveTo(w / 2, h / 2, w / 2 - rx, h / 2);
  shape.lineTo(-w / 2 + rx, h / 2);
  shape.quadraticCurveTo(-w / 2, h / 2, -w / 2, h / 2 - ry);
  shape.lineTo(-w / 2, -h / 2 + ry);
  shape.quadraticCurveTo(-w / 2, -h / 2, -w / 2 + rx, -h / 2);
  const geometry = new THREE.ShapeGeometry(shape, 6);
  const uv = geometry.getAttribute("uv");
  const position = geometry.getAttribute("position");
  for (let index = 0; index < uv.count; index += 1) {
    uv.setXY(
      index,
      position.getX(index) / w + 0.5,
      position.getY(index) / h + 0.5,
    );
  }
  return geometry;
}
