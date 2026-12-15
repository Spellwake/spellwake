import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import {
  PLAYMAT_EFFECT_MAPS,
  PLAYMAT_EFFECTS,
  playmatPattern,
  type WornPlaymatId,
} from "./playmat-effects";
import {
  attachPlaymatFinish,
  positionPlaymatLibrary,
  type PlaymatFinish,
} from "./playmat-finish";
import { createPlaymatGeometry } from "./playmat-geometry";

function finish(id: WornPlaymatId, table = true): PlaymatFinish {
  return {
    ...playmatPattern({ id, seed: 0 }, table)!,
    texture: new THREE.Texture(),
    library: new THREE.Vector4(),
    footprint: new THREE.Vector4(),
  };
}

describe("playmat wear", () => {
  test("Clean bypasses the shader and every reviewed placement has a packaged map", () => {
    expect(playmatPattern(undefined, true)).toBeNull();
    expect(playmatPattern({ id: "clean", seed: 0 }, false)).toBeNull();
    const maps = new Set<string>();
    for (const [i, { id, defaultSeed }] of PLAYMAT_EFFECTS.entries()) {
      if (id === "clean") continue;
      for (const seed of [
        defaultSeed,
        [0, 337, 470, 635, 764, 512, 856, 782][i]!,
      ]) {
        for (const table of [true, false]) {
          const pattern = playmatPattern({ id, seed }, table)!;
          expect([pattern.dx, pattern.dy]).toEqual([0, 0]);
          expect(pattern.path.endsWith("-" + seed + ".webp")).toBe(true);
          expect(pattern.path.includes("grime_table")).toBe(
            table && id === "lgs_grime",
          );
          maps.add(pattern.path);
        }
      }
    }
    expect(maps.size).toBe(16);
    expect(maps).toEqual(new Set<string>(PLAYMAT_EFFECT_MAPS));
  });
  test("all persisted rerolls keep a one-to-one UV mapping within the print boundary", () => {
    for (const { id } of PLAYMAT_EFFECTS.slice(1)) {
      const placements = new Set<string>();
      for (let seed = 100; seed <= 999; seed++) {
        const a = playmatPattern({ id, seed }, true)!;
        const b = playmatPattern({ id, seed }, false)!;
        if (
          Math.max(Math.abs(a.dx), Math.abs(a.dy)) >= 0.25 ||
          a.dx !== b.dx ||
          a.dy !== b.dy ||
          a.alt !== b.alt
        )
          throw Error(id + " " + seed);
        placements.add([a.alt, a.dx, a.dy].join(","));
      }
      expect(placements.size).toBe(900);
    }
  });
  test("the imprint tracks seat position, scale and rotation, then clears without a library", () => {
    const grime = finish("lgs_grime");
    const mat = { x: 400, y: 250, width: 800, height: 500 };
    const deck = { x: 200, y: 375, width: 100, rotateDeg: 0 };
    positionPlaymatLibrary(grime, mat, deck);
    expect(grime.library.toArray()).toEqual([0.25, 0.25, 8, 5]);
    expect(grime.footprint.x).toBe(1);
    positionPlaymatLibrary(grime, mat, {
      ...deck,
      x: 600,
      y: 125,
      width: 80,
      rotateDeg: 90,
    });
    expect(grime.library.toArray()).toEqual([0.75, 0.75, 10, 6.25]);
    expect(grime.footprint.y).toBeCloseTo(1);
    positionPlaymatLibrary(grime, mat, undefined);
    expect(grime.library.z).toBe(0);
    grime.texture.dispose();
  });
  test("creases and fraying leave shared stock geometry reusable after a change of finish", () => {
    for (const table of [true, false]) {
      const { face, backing } = createPlaymatGeometry(
        table ? 24 / 14 : 4.55,
        table ? 1 : 2.84,
        table ? 0.076 : 0.0546,
        "merrowed",
      );
      const group = new THREE.Group();
      const base = new THREE.Mesh(backing, new THREE.MeshStandardMaterial());
      const print = new THREE.Mesh(face, new THREE.MeshPhysicalMaterial());
      group.add(base, print);
      const crease = finish("creased", table);
      const release = attachPlaymatFinish(crease, group, base, print);
      expect(print.geometry).not.toBe(face);
      for (const mesh of [base, print]) {
        const p = mesh.geometry.getAttribute("position");
        expect(Array.from(p.array).every(Number.isFinite)).toBe(true);
        expect(p.count).toBeGreaterThan(face.getAttribute("position").count);
      }
      release?.();
      expect(base.geometry).toBe(backing);
      expect(print.geometry).toBe(face);
      const fray = finish("frayed", table);
      const detach = attachPlaymatFinish(fray, group, base, print);
      expect(group.children.length).toBe(3);
      detach?.();
      expect(group.children.length).toBe(2);
      crease.texture.dispose();
      fray.texture.dispose();
      face.dispose();
      backing.dispose();
      print.material.dispose();
      base.material.dispose();
    }
  });
});
