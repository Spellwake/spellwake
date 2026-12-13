/**
 * Zero-asset deterministic procedural PBR micro-detail maps for tactile tabletop surfaces.
 *
 * Generates seamless tileable tangent-space normal and roughness DataTextures in < 3 ms
 * on CPU for Near Mint sleeves, stacked card libraries and neoprene playmat edges.
 */
import * as THREE from "three";
import {
  createNeopreneRubberNormalMap,
  heightfieldToNormalTexture,
  periodicHash,
  periodicValueNoise,
} from "spellwake-renderer-benchmark/surface-detail";

export { createNeopreneRubberNormalMap };

export type TabletopMicroDetailSet = {
  /** Fine Dragon-Shield style pebbled matte sleeve normal map. */
  readonly matteSleeveNormal: THREE.DataTexture;
  /** Subtle matte polymer roughness variation matching `matteSleeveNormal`. */
  readonly matteSleeveRoughness: THREE.DataTexture;
  /** Crisp horizontal layered card-edge strata normal map for stacked decks. */
  readonly deckStackEdgeNormal: THREE.DataTexture;
  /** Fine stippled anti-slip neoprene rubber normal map for 3D playmat bases. */
  readonly neopreneRubberNormal: THREE.DataTexture;
  dispose(): void;
};

/**
 * Create seamless pebbled matte TCG sleeve normal + roughness maps (fine micro-grain).
 */
export function createMatteSleeveMicroMaps(): {
  normalMap: THREE.DataTexture;
  roughnessMap: THREE.DataTexture;
} {
  const size = 128;
  const h = new Float32Array(size * size);
  const roughData = new Uint8Array(size * size * 4);

  for (let y = 0; y < size; y++) {
    const v = y / size;
    const row = y * size;
    for (let x = 0; x < size; x++) {
      const u = x / size;
      // Fine high-frequency matte polymer micro-grain (subtle satin feel, zero coarse noise)
      const p1 = periodicValueNoise(u, v, 48, 48, 101);
      const p2 = periodicValueNoise(u, v, 96, 96, 211);
      const val = p1 * 0.58 + p2 * 0.42;
      h[row + x] = val;

      // Subtle satin matte roughness variation (0.60 .. 0.67)
      const rByte = Math.round((0.67 - val * 0.07) * 255);
      const o = (row + x) * 4;
      roughData[o] = rByte;
      roughData[o + 1] = rByte;
      roughData[o + 2] = rByte;
      roughData[o + 3] = 255;
    }
  }

  const normalMap = heightfieldToNormalTexture(h, size, size, 0.42, 5.5, 7.6);
  const roughnessMap = new THREE.DataTexture(roughData, size, size, THREE.RGBAFormat);
  roughnessMap.colorSpace = THREE.NoColorSpace;
  roughnessMap.wrapS = THREE.RepeatWrapping;
  roughnessMap.wrapT = THREE.RepeatWrapping;
  roughnessMap.repeat.set(5.5, 7.6);
  roughnessMap.magFilter = THREE.LinearFilter;
  roughnessMap.minFilter = THREE.LinearMipmapLinearFilter;
  roughnessMap.generateMipmaps = true;
  roughnessMap.needsUpdate = true;

  return { normalMap, roughnessMap };
}

/**
 * Create a seamless horizontal layered card-edge normal map for 3D library/deck stacks.
 */
export function createDeckStackEdgeNormalMap(): THREE.DataTexture {
  const w = 64;
  const hPx = 128;
  const h = new Float32Array(w * hPx);

  for (let y = 0; y < hPx; y++) {
    const v = y / hPx;
    // ~32 distinct stacked card-lip ridges per vertical repeat + slight per-card offset variance
    const stripe = Math.sin(v * Math.PI * 2 * 32);
    const cardJitter = periodicHash(0, Math.floor(v * 32), 1, 32, 307) * 0.25;
    const row = y * w;
    for (let x = 0; x < w; x++) {
      const u = x / w;
      const fiber = periodicValueNoise(u, v, 16, 64, 409) * 0.16;
      h[row + x] = 0.5 + stripe * 0.34 + cardJitter + fiber;
    }
  }

  return heightfieldToNormalTexture(h, w, hPx, 1.65, 2.0, 2.5);
}

/**
 * Build the complete tabletop micro-detail texture set with unified disposal.
 */
export function createTabletopMicroDetailSet(): TabletopMicroDetailSet {
  const { normalMap: matteSleeveNormal, roughnessMap: matteSleeveRoughness } =
    createMatteSleeveMicroMaps();
  const deckStackEdgeNormal = createDeckStackEdgeNormalMap();
  const neopreneRubberNormal = createNeopreneRubberNormalMap();

  return {
    matteSleeveNormal,
    matteSleeveRoughness,
    deckStackEdgeNormal,
    neopreneRubberNormal,
    dispose() {
      matteSleeveNormal.dispose();
      matteSleeveRoughness.dispose();
      deckStackEdgeNormal.dispose();
      neopreneRubberNormal.dispose();
    },
  };
}
