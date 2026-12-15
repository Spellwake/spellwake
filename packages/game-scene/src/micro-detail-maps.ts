/**
 * Zero-asset deterministic procedural PBR micro-detail maps for tactile tabletop surfaces.
 *
 * Generates seamless tileable tangent-space normal and roughness DataTextures in < 3 ms
 * on CPU for stacked card libraries and neoprene playmat edges.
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
  /** Crisp horizontal layered card-edge strata normal map for stacked decks. */
  readonly deckStackEdgeNormal: THREE.DataTexture;
  /** Fine stippled anti-slip neoprene rubber normal map for 3D playmat bases. */
  readonly neopreneRubberNormal: THREE.DataTexture;
  dispose(): void;
};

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
  const deckStackEdgeNormal = createDeckStackEdgeNormalMap();
  const neopreneRubberNormal = createNeopreneRubberNormalMap();

  return {
    deckStackEdgeNormal,
    neopreneRubberNormal,
    dispose() {
      deckStackEdgeNormal.dispose();
      neopreneRubberNormal.dispose();
    },
  };
}
