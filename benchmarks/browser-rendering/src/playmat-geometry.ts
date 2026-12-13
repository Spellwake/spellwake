import * as THREE from "three";
import type { PlaymatEdgeStyle } from "./playmats";

// Each station follows the perimeter. Insets are measured in the 960-wide
// print space used by drawPlaymatEdge, height as a fraction of mat thickness.
// Independent UV insets let the thread continue over the rolled lip.
type Station = readonly [
  inset: number,
  height: number,
  uvInset: number,
  tiltDegrees: number,
];
type Finish = PlaymatEdgeStyle["kind"];
const profiles: Record<Finish, readonly Station[]> = {
  merrowed: [
    [12, 1, 12, 0],
    [10, 0.975, 10, -9],
    [8.5, 1.025, 8.5, -16],
    [5.6, 1.08, 6.3, 0],
    [2.6, 1.04, 4.5, 19],
    [0.75, 0.93, 3, 48],
    [0, 0.75, 2, 90],
    [0.45, 0.56, 1.1, 126],
    [2, 0.44, 0.45, 152],
  ],
  saddle: [
    [21, 1, 21, 0],
    [18, 0.965, 18, 0],
    [15, 1, 15, -6],
    [12.5, 1, 12.5, 12],
    [11, 0.94, 11, 0],
    [9.5, 1, 9.5, -12],
    [3.2, 1, 3.2, 0],
    [1.2, 0.958, 1.2, 30],
    [0, 0.82, 0, 90],
  ],
  none: [
    [2.4, 1, 2.4, 0],
    [0.95, 0.98, 1, 22],
    [0.22, 0.93, 0.5, 52],
    [0, 0.86, 0, 90],
  ],
};
const segments = 10;
const count = 4 * (segments + 1);

export type PlaymatGeometry = {
  face: THREE.BufferGeometry;
  backing: THREE.BufferGeometry;
};

/** XY footprint, +Z printed side. Both studio and tabletop rotate this into XZ.
 * One continuous face and a recessed rubber backing share a common outline.
 */
export function createPlaymatGeometry(
  width: number,
  depth: number,
  height: number,
  finish: Finish,
): PlaymatGeometry {
  const profile = profiles[finish];
  const [join, level] = profile[profile.length - 1]!;
  const unit = width / 960;
  // The saddle stitch runs 18 units in from the edge. Leave room for
  // the innermost contour to turn without crossing itself.
  const radius = (finish === "saddle" ? 26 : 19) * unit;
  const perimeter = 2 * (width + depth - 4 * radius) + 2 * Math.PI * radius;
  const contour = Array.from({ length: count }, (_, i) => {
    const q = Math.floor(i / (segments + 1));
    const a = ((q + (i % (segments + 1)) / segments) * Math.PI) / 2;
    const x = (width / 2 - radius) * (q === 0 || q === 3 ? 1 : -1);
    const y = (depth / 2 - radius) * (q < 2 ? 1 : -1);
    const travel =
      a * radius +
      Math.ceil(q / 2) * (width - 2 * radius) +
      Math.floor(q / 2) * (depth - 2 * radius);
    return { x, y, nx: Math.cos(a), ny: Math.sin(a), travel };
  });
  function build(stations: readonly Station[], face: boolean) {
    const position: number[] = [],
      normal: number[] = [],
      uv: number[] = [],
      index: number[] = [];
    const stride = count + 1;
    for (const [row, [inset, z, uvInset, tilt]] of stations.entries()) {
      const angle = (tilt * Math.PI) / 180;
      const r = radius - inset * unit,
        texR = radius - uvInset * unit;
      for (let i = 0; i <= count; i++) {
        const { x, y, nx, ny, travel } = contour[i % count]!;
        position.push(x + r * nx, y + r * ny, z * height);
        normal.push(
          nx * Math.sin(angle),
          ny * Math.sin(angle),
          Math.cos(angle),
        );
        if (face) {
          uv.push(
            THREE.MathUtils.clamp(0.5 + (x + texR * nx) / width, 0, 1),
            THREE.MathUtils.clamp(0.5 + (y + texR * ny) / depth, 0, 1),
          );
        } else {
          // Run 12 whole repeats around the perimeter to close the seam.
          // Keep the grain stable when the seat scales in world space.
          uv.push(
            ((i === count ? perimeter : travel) / perimeter) * 12,
            z * 0.067,
          );
        }
        if (row > 0 && i < count) {
          const b = row * stride + i,
            a = b - stride;
          index.push(a, b, b + 1, a, b + 1, a + 1);
        }
      }
    }
    // Give the underside its own planar UVs so the rubber grain doesn't fan out.
    const start = face ? 0 : position.length / 3;
    if (!face) {
      const row = (stations.length - 1) * stride;
      for (let i = 0; i <= count; i++) {
        const offset = (row + i) * 3;
        const x = position[offset]!,
          y = position[offset + 1]!;
        position.push(x, y, 0);
        normal.push(0, 0, -1);
        uv.push(0.5 + x / width, 0.5 + y / depth);
      }
    }
    const center = position.length / 3;
    position.push(0, 0, face ? height : 0);
    normal.push(0, 0, face ? 1 : -1);
    uv.push(0.5, 0.5);
    for (let i = start; i < start + count; i++) {
      if (face) index.push(center, i, i + 1);
      else index.push(center, i + 1, i);
    }
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute(
      "position",
      new THREE.Float32BufferAttribute(position, 3),
    );
    geometry.setAttribute(
      "normal",
      new THREE.Float32BufferAttribute(normal, 3),
    );
    geometry.setAttribute("uv", new THREE.Float32BufferAttribute(uv, 2));
    geometry.setIndex(index);
    return geometry;
  }
  return {
    face: build(profile, true),
    backing: build(
      [
        [join, level, 0, 90],
        [join, 0.24, 0, 90],
        [join + 0.5, 0.09, 0, 126],
        [join + 2, 0, 0, 180],
      ],
      false,
    ),
  };
}

/** The caller owns the normal texture, shared across seats for a live scene. */
export function createPlaymatBackingMaterial(normalMap: THREE.Texture) {
  return new THREE.MeshStandardMaterial({
    color: 0x21232a,
    roughness: 0.91,
    metalness: 0,
    normalMap,
    normalScale: new THREE.Vector2(0.41, 0.41),
  });
}
