import { expect, test } from "bun:test";
import * as THREE from "three";
import {
  buildLuxuryCubeBoxRig,
  CUBE_PRINT_ASPECT,
  CUBE_FLAP_HEIGHT,
  CUBE_FLAP_WIDTH,
} from "./cube-box-geometry";
import { CLASSIC_GOLD_COLOR } from "./cube-art-palette";
import { LEATHER_TILES_PER_UNIT } from "./leather-material";

test("the Cube keeps the deck's grain density on the flap, fold and lower band", () => {
  const rig = buildLuxuryCubeBoxRig(new THREE.Color(CLASSIC_GOLD_COLOR));
  const flap = rig.root.getObjectByName("PrintedFlap");
  const tray = rig.root.getObjectByProperty(
    "material",
    rig.leatherMaterials[1],
  );
  if (!(flap instanceof THREE.Mesh) || !(tray instanceof THREE.Mesh)) {
    throw new Error("Missing leather panels.");
  }
  expect(LEATHER_TILES_PER_UNIT).toBe(2);
  for (const mesh of [flap, tray]) {
    const geometry: THREE.BufferGeometry = mesh.geometry;
    const position = geometry.getAttribute("position");
    const normal = geometry.getAttribute("normal");
    const grain = geometry.getAttribute("uv1");
    const plane = new THREE.Box2();
    const texture = new THREE.Box2();
    for (let i = 0; i < position.count; i++) {
      if (normal.getZ(i) < 0.99999) continue;
      plane.expandByPoint(
        new THREE.Vector2(position.getX(i), position.getY(i)),
      );
      texture.expandByPoint(new THREE.Vector2(grain.getX(i), grain.getY(i)));
    }
    const span = plane.getSize(new THREE.Vector2());
    const tiles = texture.getSize(new THREE.Vector2());
    expect(tiles.x / span.x).toBeCloseTo(LEATHER_TILES_PER_UNIT, 4);
    expect(tiles.y / span.y).toBeCloseTo(LEATHER_TILES_PER_UNIT, 4);
  }
});

test("the continuous upright print lifts with the flap while the tray stays planted", () => {
  const rig = buildLuxuryCubeBoxRig(new THREE.Color(CLASSIC_GOLD_COLOR));
  const print = rig.root.getObjectByName("PrintedFlap");
  const tray = rig.root.getObjectByProperty(
    "material",
    rig.leatherMaterials[1],
  );
  if (!(print instanceof THREE.Mesh) || !(tray instanceof THREE.Mesh)) {
    throw new Error("Expected the print and tray to be separate meshes.");
  }
  const geometry = print.geometry as THREE.BufferGeometry;
  geometry.computeBoundingBox();
  const size = geometry.boundingBox?.getSize(new THREE.Vector3());
  if (!size) throw new Error("Missing print bounds.");
  const pos = geometry.getAttribute("position");
  const uv = geometry.getAttribute("uv");
  const grain = geometry.getAttribute("uv1");
  const groups = geometry.groups.filter((group) => group.materialIndex === 1);
  expect(groups).toHaveLength(2);
  expect(print.material[1]).toBe(rig.frontArtMaterial);
  // Paired vertices from either side of the top/front boundary must sample
  // the same texel. At the flat face the print has square physical pixels.
  const coords = new Map<string, number>();
  const grainCoords = new Map<string, number>();
  let joined = 0;
  let flat = 0;
  for (const { start, count } of groups) {
    const seen = new Set(coords.keys());
    for (let i = start; i < start + count; i++) {
      const point = new THREE.Vector3().fromBufferAttribute(pos, i);
      const key = point.toArray().join(",");
      const v = uv.getY(i);
      if (seen.has(key)) {
        expect(v).toBeCloseTo(coords.get(key) ?? -1, 5);
        expect(grain.getY(i)).toBeCloseTo(grainCoords.get(key) ?? -1, 5);
        joined++;
      }
      coords.set(key, v);
      grainCoords.set(key, grain.getY(i));
      if (Math.abs(point.y) < size.y / 2 - 0.056 && point.z > 0.074) {
        flat++;
        expect(uv.getX(i)).toBeCloseTo(0.5 + point.x / size.x);
        expect(v).toBeCloseTo(
          1 - ((size.y / 2 + point.y) * CUBE_PRINT_ASPECT) / size.x,
        );
      }
    }
  }
  expect(flat).toBeGreaterThan(0);
  expect(joined).toBeGreaterThan(1);
  expect(Math.min(...coords.values())).toBeCloseTo(0);
  expect(Math.max(...coords.values())).toBeCloseTo(1, 1);

  const closed = print.getWorldPosition(new THREE.Vector3());
  const base = tray.getWorldPosition(new THREE.Vector3());
  for (const fraction of [0.5, 1, 0]) {
    rig.setPose(fraction);
    const center = print.getWorldPosition(new THREE.Vector3());
    if (fraction > 0) expect(center.y).toBeGreaterThan(closed.y);
    else expect(center.equals(closed)).toBe(true);
    expect(tray.getWorldPosition(new THREE.Vector3()).equals(base)).toBe(true);
  }
});

test("stitches follow both closed seams at an even pitch as the lid lifts", () => {
  const rig = buildLuxuryCubeBoxRig(new THREE.Color(CLASSIC_GOLD_COLOR));
  for (const name of ["FlapStitches", "BaseStitches"]) {
    const seam = rig.root.getObjectByName(name);
    if (!(seam instanceof THREE.InstancedMesh)) {
      throw new Error(`Expected a single instanced seam for ${name}.`);
    }
    const matrix = new THREE.Matrix4();
    const points = Array.from({ length: seam.count }, (_, i) => {
      seam.getMatrixAt(i, matrix);
      return new THREE.Vector3().setFromMatrixPosition(matrix);
    });
    const box = new THREE.Box3().setFromPoints(points);
    const span = box.getSize(new THREE.Vector3());
    if (name === "FlapStitches") {
      expect((CUBE_FLAP_WIDTH - span.x) / 2).toBeCloseTo(0.065, 3);
      expect((CUBE_FLAP_HEIGHT - span.y) / 2).toBeCloseTo(0.065, 3);
    } else {
      expect(span.x).toBeGreaterThan(2.2);
      expect(span.z).toBeGreaterThan(1.1);
    }

    // Include the final corner where the thread returns to its first stitch.
    const pitches = points.map((point, i) =>
      point.distanceTo(points[(i + 1) % points.length] ?? point),
    );
    expect(Math.min(...pitches)).toBeGreaterThan(0.037);
    expect(Math.max(...pitches)).toBeLessThan(0.041);
    rig.setPose(0);
    const closed = seam.getWorldPosition(new THREE.Vector3());
    rig.setPose(1);
    const lifted = seam.getWorldPosition(new THREE.Vector3());
    expect(lifted.y > closed.y).toBe(name === "FlapStitches");
  }
});

test("a new showcase dye changes the hide and keeps the waxed thread charcoal", () => {
  const gold = new THREE.Color(CLASSIC_GOLD_COLOR);
  const rig = buildLuxuryCubeBoxRig(gold);
  const seam = rig.root.getObjectByName("FlapStitches");
  if (
    !(seam instanceof THREE.InstancedMesh) ||
    !(seam.material instanceof THREE.MeshStandardMaterial)
  )
    throw Error("Missing stitched flap.");
  for (const dye of [0xc43625, 0x2759c4]) {
    const color = new THREE.Color(dye);
    rig.setFinish(color, gold);
    expect(seam.material.color.getHex()).toBe(
      new THREE.Color(0.016, 0.019, 0.026).getHex(),
    );
    for (const hide of rig.leatherMaterials)
      expect(hide.color.r > hide.color.b).toBe(color.r > color.b);
  }
});
