import { expect, test } from "bun:test";
import * as THREE from "three";
import { createPlaymatGeometry } from "./playmat-geometry";
import { ALL_PLAYMATS } from "./playmats";

const finishes = new Set(ALL_PLAYMATS.map((mat) => mat.edge.kind));
for (const kind of finishes) {
  for (const [width, depth, height] of [
    [4.55, 2.84, 0.0546],
    [24 / 14, 1, 0.076],
  ] as const) {
    test(`${kind} mat at ${width} has a flat print bed, closed perimeter and valid normals`, () => {
      const { face, backing } = createPlaymatGeometry(
        width,
        depth,
        height,
        kind,
      );
      const edges = new Map<string, number>();
      const bounds = new THREE.Box3();
      for (const part of [face, backing]) {
        const pos = part.getAttribute("position"),
          norm = part.getAttribute("normal"),
          uv = part.getAttribute("uv");
        part.computeBoundingBox();
        bounds.union(part.boundingBox!);
        const indices = part.index!;
        for (let i = 0; i < indices.count; i += 3) {
          const normal = new THREE.Vector3();
          const points = [0, 1, 2].map((j) => {
            const v = indices.getX(i + j);
            normal.add(new THREE.Vector3().fromBufferAttribute(norm, v));
            return new THREE.Vector3().fromBufferAttribute(pos, v);
          });
          // The fan across the flat print must not interpolate a beveled edge normal.
          if (part === face && indices.getX(i) === pos.count - 1) {
            expect(normal.z).toBeCloseTo(3, 6);
          }
          const [a, b, c] = points;
          expect(
            new THREE.Triangle(a!, b!, c!)
              .getNormal(new THREE.Vector3())
              .dot(normal),
          ).toBeGreaterThan(0);
          const keys = points.map((p) =>
            p
              .toArray()
              .map((v) => Math.round(v * 1e7))
              .join(","),
          );
          for (let j = 0; j < 3; j++) {
            const key = [keys[j], keys[(j + 1) % 3]].sort().join("/");
            edges.set(key, (edges.get(key) ?? 0) + 1);
          }
        }
        if (part === face) {
          const center = pos.count - 1;
          expect(pos.getZ(center)).toBeCloseTo(height, 6);
          expect(uv.getX(center)).toBe(0.5);
          expect(uv.getY(center)).toBe(0.5);
          expect(Array.from(uv.array).every((v) => v >= 0 && v <= 1)).toBe(
            true,
          );
        }
        part.dispose();
      }
      expect(new Set(edges.values())).toEqual(new Set([2]));
      expect(bounds.max.x - bounds.min.x).toBeCloseTo(width, 6);
      expect(bounds.max.y - bounds.min.y).toBeCloseTo(depth, 6);
      expect(bounds.min.z).toBe(0);
      expect(bounds.max.z).toBeCloseTo(
        height * (kind === "merrowed" ? 1.08 : 1),
        6,
      );
    });
  }
}
