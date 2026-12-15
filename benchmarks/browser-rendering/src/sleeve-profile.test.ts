import { expect, test } from "bun:test";
import * as THREE from "three";
import {
  createPressedSleeveSeam,
  type SleeveFilmProfile,
} from "./sleeve-profile";
import {
  createCardSilhouette,
  createCardStockGeometry,
  createDeckLayerGeometry,
  createDeckStackBandGeometry,
  createSoftSleeveGeometries,
} from "./card-geometry";

const contour = [
  new THREE.Vector2(-1, -2),
  new THREE.Vector2(1, -2),
  new THREE.Vector2(1, 2),
  new THREE.Vector2(-1, 2),
  new THREE.Vector2(-1, -2),
];
const profile: SleeveFilmProfile = {
  panelScaleX: 0.95,
  panelScaleY: 0.975,
  panelOffsetY: 0.05,
  backZ: -0.0136,
  frontZ: 0.012,
  sealThickness: 0.002,
  openingY: 1.999,
};

test("pressed seal fits both offset panels and compresses only the outer margin", () => {
  const geometry = createPressedSleeveSeam(contour, profile);
  const positions = geometry.getAttribute("position");
  const points = Array.from({ length: positions.count }, (_, i) =>
    new THREE.Vector3().fromBufferAttribute(positions, i),
  );
  for (const panelZ of [profile.frontZ, profile.backZ]) {
    for (const point of contour.slice(0, -1))
      expect(
        points.some(
          (p) =>
            Math.abs(p.x - point.x * profile.panelScaleX) < 1e-6 &&
            Math.abs(
              p.y - (point.y * profile.panelScaleY + profile.panelOffsetY),
            ) < 1e-6 &&
            Math.abs(p.z - panelZ) < 1e-6,
        ),
      ).toBe(true);
  }
  const weld = points.filter(
    (p) => Math.abs(Math.abs(p.x) - 1) < 1e-6 || Math.abs(p.y + 2) < 1e-6,
  );
  const depth =
    Math.max(...weld.map((p) => p.z)) - Math.min(...weld.map((p) => p.z));
  expect(depth).toBeCloseTo(profile.sealThickness, 7);
  expect(depth).toBeLessThan((profile.frontZ - profile.backZ) / 10);
  geometry.dispose();
});

test("the sleeve opening has no closing triangles and shading normals remain finite", () => {
  const geometry = createPressedSleeveSeam(contour, profile);
  const positions = geometry.getAttribute("position");
  const index = geometry.getIndex();
  expect(index).not.toBeNull();
  if (!index) throw new Error("Expected indexed sleeve geometry");
  for (let i = 0; i < index.count; i += 3) {
    const ys = [index.getX(i), index.getX(i + 1), index.getX(i + 2)].map(
      (vertex) => positions.getY(vertex),
    );
    expect(ys.every((y) => y > profile.openingY)).toBe(false);
  }
  expect(
    Array.from(geometry.getAttribute("normal").array).every(Number.isFinite),
  ).toBe(true);
  geometry.dispose();
});

function triangleCount(geometry: THREE.BufferGeometry): number {
  const index = geometry.getIndex();
  return index ? index.count / 3 : geometry.getAttribute("position").count / 3;
}

test("table-detail card and sleeve geometries preserve bounds while cutting triangle cost", () => {
  const shape = createCardSilhouette();
  const highSleeve = createSoftSleeveGeometries("high");
  const tableSleeve = createSoftSleeveGeometries("table");
  const highStock = createCardStockGeometry(shape, "high");
  const tableStock = createCardStockGeometry(shape, "table");

  expect(triangleCount(tableSleeve.seam)).toBeLessThan(
    triangleCount(highSleeve.seam) / 3,
  );
  expect(triangleCount(tableStock)).toBeLessThan(triangleCount(highStock) / 4);

  tableSleeve.seam.computeBoundingBox();
  highSleeve.seam.computeBoundingBox();
  expect(tableSleeve.seam.boundingBox!.min.z).toBeCloseTo(
    highSleeve.seam.boundingBox!.min.z,
    5,
  );
  expect(tableSleeve.seam.boundingBox!.max.z).toBeCloseTo(
    highSleeve.seam.boundingBox!.max.z,
    5,
  );

  for (const geo of [
    highSleeve.backFace,
    highSleeve.stock,
    highSleeve.seam,
    highSleeve.frontFilm,
    tableSleeve.backFace,
    tableSleeve.stock,
    tableSleeve.seam,
    tableSleeve.frontFilm,
    highStock,
    tableStock,
  ]) {
    geo.dispose();
  }
});

test("deck stack band omits occluded caps, spans unit Z, and has outward finite normals", () => {
  const band = createDeckStackBandGeometry(5);
  const fullPlate = createDeckLayerGeometry();
  expect(triangleCount(band)).toBeLessThan(triangleCount(fullPlate) / 2);

  band.computeBoundingBox();
  expect(band.boundingBox!.min.z).toBeCloseTo(-0.5, 5);
  expect(band.boundingBox!.max.z).toBeCloseTo(0.5, 5);

  const pos = band.getAttribute("position");
  const norm = band.getAttribute("normal");
  for (let i = 0; i < pos.count; i++) {
    const nx = norm.getX(i);
    const ny = norm.getY(i);
    const nz = norm.getZ(i);
    expect(Number.isFinite(nx) && Number.isFinite(ny) && Number.isFinite(nz)).toBe(true);
    expect(Math.abs(nz)).toBeLessThan(1e-4);
    expect(nx * pos.getX(i) + ny * pos.getY(i)).toBeGreaterThan(0);
  }
  band.dispose();
  fullPlate.dispose();
});
