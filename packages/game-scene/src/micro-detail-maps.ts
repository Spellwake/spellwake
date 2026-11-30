/**
 * Zero-asset deterministic procedural PBR micro-detail maps for tactile tabletop surfaces.
 *
 * Generates seamless tileable tangent-space normal and roughness DataTextures in < 3 ms
 * on CPU so Near Mint sleeves, stacked card libraries, beveled neoprene playmat edges,
 * and felt fallback tables catch directional room light like physical tabletop materials.
 */
import * as THREE from "three";

export type TabletopMicroDetailSet = {
  /** Fine Dragon-Shield style pebbled matte sleeve normal map. */
  readonly matteSleeveNormal: THREE.DataTexture;
  /** Subtle matte polymer roughness variation matching `matteSleeveNormal`. */
  readonly matteSleeveRoughness: THREE.DataTexture;
  /** Crisp horizontal layered card-edge strata normal map for stacked decks. */
  readonly deckStackEdgeNormal: THREE.DataTexture;
  /** Fine stippled anti-slip neoprene rubber normal map for 3D playmat bases. */
  readonly neopreneRubberNormal: THREE.DataTexture;
  /** Seamless woven wool-baize cloth normal map for the procedural felt tabletop. */
  readonly feltWeaveNormal: THREE.DataTexture;
  dispose(): void;
};

/** Deterministic integer hash in [0, 1) with seamless periodic wrap. */
function periodicHash(ix: number, iy: number, periodX: number, periodY: number, seed: number): number {
  const wx = ((ix % periodX) + periodX) % periodX;
  const wy = ((iy % periodY) + periodY) % periodY;
  let n = (wx * 374761393 + wy * 668265263 + seed * 1442695041) | 0;
  n = ((n ^ (n >>> 13)) * 1274126177) | 0;
  return ((n ^ (n >>> 16)) >>> 0) / 4294967296;
}

/** Smoothly interpolated periodic 2D value noise in [0, 1). */
function periodicValueNoise(
  u: number,
  v: number,
  freqX: number,
  freqY: number,
  seed: number,
): number {
  const gx = u * freqX;
  const gy = v * freqY;
  const x0 = Math.floor(gx);
  const y0 = Math.floor(gy);
  const fx = gx - x0;
  const fy = gy - y0;
  const sx = fx * fx * (3 - 2 * fx);
  const sy = fy * fy * (3 - 2 * fy);

  const n00 = periodicHash(x0, y0, freqX, freqY, seed);
  const n10 = periodicHash(x0 + 1, y0, freqX, freqY, seed);
  const n01 = periodicHash(x0, y0 + 1, freqX, freqY, seed);
  const n11 = periodicHash(x0 + 1, y0 + 1, freqX, freqY, seed);

  const nx0 = n00 + (n10 - n00) * sx;
  const nx1 = n01 + (n11 - n01) * sx;
  return nx0 + (nx1 - nx0) * sy;
}

/** Convert a periodic grayscale heightfield [0..1] into a seamless tangent-space normal DataTexture. */
function heightfieldToNormalTexture(
  height: Float32Array,
  width: number,
  heightPx: number,
  strength: number,
  repeatX: number,
  repeatY: number,
): THREE.DataTexture {
  const data = new Uint8Array(width * heightPx * 4);
  for (let y = 0; y < heightPx; y++) {
    const ym = (y - 1 + heightPx) % heightPx;
    const yp = (y + 1) % heightPx;
    const r0 = ym * width;
    const r1 = y * width;
    const r2 = yp * width;
    for (let x = 0; x < width; x++) {
      const xm = (x - 1 + width) % width;
      const xp = (x + 1) % width;

      const tl = height[r0 + xm]!;
      const tc = height[r0 + x]!;
      const tr = height[r0 + xp]!;
      const ml = height[r1 + xm]!;
      const mr = height[r1 + xp]!;
      const bl = height[r2 + xm]!;
      const bc = height[r2 + x]!;
      const br = height[r2 + xp]!;

      const dx = (tr + 2 * mr + br - (tl + 2 * ml + bl)) * strength;
      const dy = (bl + 2 * bc + br - (tl + 2 * tc + tr)) * strength;
      const dz = 1.0;
      const inv = 1.0 / Math.hypot(dx, dy, dz);

      const o = (r1 + x) * 4;
      data[o] = Math.max(0, Math.min(255, Math.round((-dx * inv * 0.5 + 0.5) * 255)));
      data[o + 1] = Math.max(0, Math.min(255, Math.round((-dy * inv * 0.5 + 0.5) * 255)));
      data[o + 2] = Math.max(0, Math.min(255, Math.round((dz * inv * 0.5 + 0.5) * 255)));
      data[o + 3] = 255;
    }
  }

  const tex = new THREE.DataTexture(data, width, heightPx, THREE.RGBAFormat);
  tex.colorSpace = THREE.NoColorSpace;
  tex.wrapS = THREE.RepeatWrapping;
  tex.wrapT = THREE.RepeatWrapping;
  tex.repeat.set(repeatX, repeatY);
  tex.magFilter = THREE.LinearFilter;
  tex.minFilter = THREE.LinearMipmapLinearFilter;
  tex.generateMipmaps = true;
  tex.needsUpdate = true;
  return tex;
}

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
 * Create a seamless anti-slip stippled rubber normal map for 3D beveled neoprene playmat bases.
 */
export function createNeopreneRubberNormalMap(): THREE.DataTexture {
  const size = 128;
  const h = new Float32Array(size * size);
  for (let y = 0; y < size; y++) {
    const v = y / size;
    const row = y * size;
    for (let x = 0; x < size; x++) {
      const u = x / size;
      const n1 = periodicValueNoise(u, v, 24, 24, 503);
      const n2 = periodicValueNoise(u, v, 48, 48, 607);
      // Subtle sharkskin/diamond rubber stipple
      const diamond = 0.5 + 0.5 * Math.sin((u + v) * Math.PI * 2 * 16) * Math.sin((u - v) * Math.PI * 2 * 16);
      h[row + x] = n1 * 0.45 + n2 * 0.30 + diamond * 0.25;
    }
  }
  return heightfieldToNormalTexture(h, size, size, 1.4, 8.0, 5.0);
}

/**
 * Create a seamless woven wool-baize normal map for the procedural felt tabletop fallback.
 */
export function createFeltWeaveNormalMap(): THREE.DataTexture {
  const size = 128;
  const h = new Float32Array(size * size);
  for (let y = 0; y < size; y++) {
    const v = y / size;
    const row = y * size;
    for (let x = 0; x < size; x++) {
      const u = x / size;
      // Soft organic wool-baize fiber nap with whisper-subtle weave (avoids visible grid stripes)
      const warp = Math.sin(u * Math.PI * 2 * 32) * 0.05;
      const weft = Math.sin(v * Math.PI * 2 * 32) * 0.05;
      const nap1 = periodicValueNoise(u, v, 24, 24, 709) * 0.54;
      const nap2 = periodicValueNoise(u, v, 64, 64, 823) * 0.36;
      h[row + x] = 0.5 + warp + weft + (nap1 + nap2 - 0.45);
    }
  }
  return heightfieldToNormalTexture(h, size, size, 0.58, 28.0, 18.0);
}

/**
 * Build the complete tabletop micro-detail texture set with unified disposal.
 */
export function createTabletopMicroDetailSet(): TabletopMicroDetailSet {
  const { normalMap: matteSleeveNormal, roughnessMap: matteSleeveRoughness } =
    createMatteSleeveMicroMaps();
  const deckStackEdgeNormal = createDeckStackEdgeNormalMap();
  const neopreneRubberNormal = createNeopreneRubberNormalMap();
  const feltWeaveNormal = createFeltWeaveNormalMap();

  return {
    matteSleeveNormal,
    matteSleeveRoughness,
    deckStackEdgeNormal,
    neopreneRubberNormal,
    feltWeaveNormal,
    dispose() {
      matteSleeveNormal.dispose();
      matteSleeveRoughness.dispose();
      deckStackEdgeNormal.dispose();
      neopreneRubberNormal.dispose();
      feltWeaveNormal.dispose();
    },
  };
}
