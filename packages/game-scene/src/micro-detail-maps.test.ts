import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import {
  createDeckStackEdgeNormalMap,
  createFeltWeaveNormalMap,
  createMatteSleeveMicroMaps,
  createNeopreneRubberNormalMap,
  createTabletopMicroDetailSet,
} from "./micro-detail-maps";

function assertValidTangentNormalMap(tex: THREE.DataTexture): void {
  const data = tex.image.data as Uint8Array;
  expect(data.length).toBe(tex.image.width * tex.image.height * 4);
  expect(tex.colorSpace).toBe(THREE.NoColorSpace);
  expect(tex.wrapS).toBe(THREE.RepeatWrapping);
  expect(tex.wrapT).toBe(THREE.RepeatWrapping);

  let minZ = 255;
  let varianceX = 0;
  for (let i = 0; i < data.length; i += 4) {
    const nx = data[i]!;
    const nz = data[i + 2]!;
    const na = data[i + 3]!;
    if (nz < minZ) minZ = nz;
    varianceX += Math.abs(nx - 128);
    expect(na).toBe(255);
  }
  // Tangent-space normals must point outward (+Z > 0.5 -> byte > 128) and carry real relief
  expect(minZ).toBeGreaterThan(128);
  expect(varianceX / (data.length / 4)).toBeGreaterThan(1.5);
}

describe("tabletop micro-detail PBR maps", () => {
  test("matte sleeve maps are deterministic and valid tangent-space normals", () => {
    const a = createMatteSleeveMicroMaps();
    const b = createMatteSleeveMicroMaps();
    assertValidTangentNormalMap(a.normalMap);
    expect(Buffer.from(a.normalMap.image.data as Uint8Array)).toEqual(
      Buffer.from(b.normalMap.image.data as Uint8Array),
    );
    expect(Buffer.from(a.roughnessMap.image.data as Uint8Array)).toEqual(
      Buffer.from(b.roughnessMap.image.data as Uint8Array),
    );
    a.normalMap.dispose();
    a.roughnessMap.dispose();
    b.normalMap.dispose();
    b.roughnessMap.dispose();
  });

  test("deck stack edge, neoprene rubber, and felt weave normal maps carry valid relief", () => {
    const deck = createDeckStackEdgeNormalMap();
    const rubber = createNeopreneRubberNormalMap();
    const felt = createFeltWeaveNormalMap();

    assertValidTangentNormalMap(deck);
    assertValidTangentNormalMap(rubber);
    assertValidTangentNormalMap(felt);

    deck.dispose();
    rubber.dispose();
    felt.dispose();
  });

  test("createTabletopMicroDetailSet builds and disposes cleanly", () => {
    const set = createTabletopMicroDetailSet();
    assertValidTangentNormalMap(set.matteSleeveNormal);
    assertValidTangentNormalMap(set.deckStackEdgeNormal);
    assertValidTangentNormalMap(set.neopreneRubberNormal);
    assertValidTangentNormalMap(set.feltWeaveNormal);
    expect(() => set.dispose()).not.toThrow();
  });
});
