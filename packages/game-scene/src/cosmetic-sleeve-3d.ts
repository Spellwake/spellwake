import { isCardBackPrint, printPaths, type CardBackPrint } from "./card-back-prints";
import {
  holderMaterial,
  sleeveAssetBase,
  specialtyFinish,
  specialtyMaterial,
} from "./specialty-sleeve";
import { spellwakePaths } from "./spellwake-paths";
import * as THREE from "three";
import {
  cleanCardCornerWedges,
  cleanThreeTextureCorners,
} from "@spellwake/stage-3d";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { sharedWebGLStudio } from "@spellwake/stage-3d";
import {
  CARD_HEIGHT,
  CARD_THICKNESS_SCALE,
  CARD_WIDTH,
  SLEEVE_CORNER_RADIUS,
  SLEEVE_HEIGHT,
  SLEEVE_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createMappedFaceGeometry,
  createPressedSleeveSeam,
} from "spellwake-renderer-benchmark/card-geometry";
import {
  PATREON_SLEEVE_CONFIGS,
  createPatreonPbrTextures,
  isPatreonTierSlug,
  paintPatreonSurface2D,
  type PatreonSleeveMaterialConfig,
  type PatreonTierSlug,
} from "./patreon-cosmetics-procedural";

export {
  PATREON_SLEEVE_CONFIGS,
  isPatreonTierSlug,
  type PatreonSleeveMaterialConfig,
  type PatreonTierSlug,
};

type ApprovedSleevePbrMaps = {
  matteNormal: THREE.Texture;
  matteRoughness: THREE.Texture;
  matteAo: THREE.Texture;
  glossNormal: THREE.Texture;
  glossAo: THREE.Texture;
};

function ensureUv2(geo: THREE.BufferGeometry): void {
  if (geo.attributes.uv2 || !geo.attributes.uv) return;
  const uv = geo.attributes.uv as THREE.BufferAttribute;
  geo.setAttribute("uv2", new THREE.BufferAttribute(uv.array.slice(0), 2));
}

/**
 * Generates a fine, high-frequency micro-pebbled polypropylene normal, roughness,
 * and subtle welded-seam AO map set shared by all matte sleeves (Obsidian Charcoal
 * Matte, Spellwake Midnight Matte, and all 12 Classic Solid Color Matte sleeves).
 *
 * Unlike coarse stucco noise, real tournament matte sleeves (e.g. Dragon Shield
 * Matte / Katana) have tight, smooth micro-domes that catch crisp satin highlights
 * without absorbing light into a chalky/faded grey haze, framed by a smoother
 * heat-welded seam along the left, right, and bottom edges.
 */
let cachedMicroPebbleBuffers: {
  W: number;
  H: number;
  normalData: Uint8Array;
  roughData: Uint8Array;
  aoData: Uint8Array;
} | null = null;

function getMicroPebbleBuffers(): {
  W: number;
  H: number;
  normalData: Uint8Array;
  roughData: Uint8Array;
  aoData: Uint8Array;
} {
  if (cachedMicroPebbleBuffers) return cachedMicroPebbleBuffers;
  const W = 512;
  const H = 716;

  // Smooth deterministic value-noise hash for fine rounded micro-pebbles
  const hash2 = (ix: number, iy: number): number => {
    let n = (ix * 374761393 + iy * 668265263) | 0;
    n = Math.imul(n ^ (n >>> 13), 1274126177);
    return ((n ^ (n >>> 16)) >>> 0) / 4294967295;
  };

  // Evaluate smooth rounded micro-dome height at pixel (x, y) using a jittered
  // cellular grid (cell size ~3.6px => tight tournament polypropylene micro-pebble).
  const cellSize = 3.6;
  const invCell = 1 / cellSize;
  const heights = new Float32Array(W * H);

  for (let y = 0; y < H; y++) {
    const gy = y * invCell;
    const cy = Math.floor(gy);
    for (let x = 0; x < W; x++) {
      const gx = x * invCell;
      const cx = Math.floor(gx);

      // Weld border mask: smooth lip along left, right, and bottom edges (open top)
      const edgeDist = Math.min(x, W - 1 - x, H - 1 - y);
      const weldMask =
        edgeDist < 12 ? 1.0 - Math.max(0, (edgeDist - 4) / 8) : 0.0;

      let minD2 = 9.0;
      for (let oy = -1; oy <= 1; oy++) {
        const ny = cy + oy;
        for (let ox = -1; ox <= 1; ox++) {
          const nx = cx + ox;
          const jx = nx + 0.18 + 0.64 * hash2(nx * 2 + 1, ny * 2 + 1);
          const jy = ny + 0.18 + 0.64 * hash2(nx * 2 + 17, ny * 2 + 31);
          const dx = gx - jx;
          const dy = gy - jy;
          const d2 = dx * dx + dy * dy;
          if (d2 < minD2) minD2 = d2;
        }
      }

      // Smooth rounded dome profile (1 at pebble crest, 0 in valley)
      const dome = Math.max(0, 1.0 - minD2 * 1.45);
      const smoothDome = dome * dome * (3.0 - 2.0 * dome);
      // Gentle macro variation so the surface feels organic, not tiled
      const macro =
        0.5 +
        0.5 * Math.sin(x * 0.045 + y * 0.028) * Math.cos(y * 0.037 - x * 0.021);
      // Slight raised seam ridge right at the weld crease
      const seamRidge =
        edgeDist >= 8 && edgeDist <= 14
          ? Math.sin(((edgeDist - 8) / 6) * Math.PI) * 0.22
          : 0.0;

      heights[y * W + x] =
        smoothDome * (1.0 - weldMask * 0.85) * 0.88 + macro * 0.06 + seamRidge;
    }
  }

  const normalData = new Uint8Array(W * H * 4);
  const roughData = new Uint8Array(W * H * 4);
  const aoData = new Uint8Array(W * H * 4);
  const normalStrength = 2.35;

  for (let y = 0; y < H; y++) {
    const ym = y > 0 ? y - 1 : 0;
    const yp = y < H - 1 ? y + 1 : H - 1;
    for (let x = 0; x < W; x++) {
      const xm = x > 0 ? x - 1 : 0;
      const xp = x < W - 1 ? x + 1 : W - 1;

      const hL = heights[y * W + xm]!;
      const hR = heights[y * W + xp]!;
      const hU = heights[ym * W + x]!;
      const hD = heights[yp * W + x]!;
      const hC = heights[y * W + x]!;

      const dx = (hL - hR) * normalStrength;
      const dy = (hU - hD) * normalStrength;
      const dz = 1.0;
      const invLen = 1.0 / Math.hypot(dx, dy, dz);

      const idx = (y * W + x) * 4;
      normalData[idx] = Math.round((dx * invLen * 0.5 + 0.5) * 255);
      normalData[idx + 1] = Math.round((dy * invLen * 0.5 + 0.5) * 255);
      normalData[idx + 2] = Math.round((dz * invLen * 0.5 + 0.5) * 255);
      normalData[idx + 3] = 255;

      // Satin-matte polypropylene roughness: pebble crests are slightly smoother
      // (catching crisp micro-highlights), valleys slightly more diffuse, welded edge satin-smooth.
      const edgeDist = Math.min(x, W - 1 - x, H - 1 - y);
      const weldMask =
        edgeDist < 12 ? 1.0 - Math.max(0, (edgeDist - 4) / 8) : 0.0;
      const fieldRough = 0.55 - hC * 0.14; // 0.41..0.55
      const rVal = Math.round(
        (fieldRough * (1.0 - weldMask) + 0.25 * weldMask) * 255,
      );
      roughData[idx] = rVal;
      roughData[idx + 1] = rVal;
      roughData[idx + 2] = rVal;
      roughData[idx + 3] = 255;

      // Clean, subtle AO (never muddies dark pigments)
      const seamDip = edgeDist >= 9 && edgeDist <= 13 ? 0.08 : 0.0;
      const aoVal = Math.round((0.91 + hC * 0.09 - seamDip) * 255);
      aoData[idx] = aoVal;
      aoData[idx + 1] = aoVal;
      aoData[idx + 2] = aoVal;
      aoData[idx + 3] = 255;
    }
  }

  cachedMicroPebbleBuffers = { W, H, normalData, roughData, aoData };
  return cachedMicroPebbleBuffers;
}

function createMicroPebbleMatteMaps(
  trackTex: <T extends THREE.Texture>(tex: T) => T,
): {
  matteNormal: THREE.Texture;
  matteRoughness: THREE.Texture;
  matteAo: THREE.Texture;
} {
  const { W, H, normalData, roughData, aoData } = getMicroPebbleBuffers();
  const makeDataTex = (data: Uint8Array): THREE.DataTexture => {
    const tex = new THREE.DataTexture(data, W, H, THREE.RGBAFormat);
    tex.colorSpace = THREE.NoColorSpace;
    tex.anisotropy = 8;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    tex.needsUpdate = true;
    return trackTex(tex);
  };

  return {
    matteNormal: makeDataTex(normalData),
    matteRoughness: makeDataTex(roughData),
    matteAo: makeDataTex(aoData),
  };
}

function loadApprovedSleevePbrMaps(
  loader: THREE.TextureLoader,
  trackTex: <T extends THREE.Texture>(tex: T) => T,
): ApprovedSleevePbrMaps {
  const loadLinear = (filename: string): THREE.Texture => {
    const tex = loader.load(`${sleeveAssetBase}materials/sleeves/${filename}`);
    tex.colorSpace = THREE.NoColorSpace;
    tex.anisotropy = 8;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    return trackTex(tex);
  };
  const microMatte = createMicroPebbleMatteMaps(trackTex);
  return {
    matteNormal: microMatte.matteNormal,
    matteRoughness: microMatte.matteRoughness,
    matteAo: microMatte.matteAo,
    glossNormal: loadLinear("sleeve_gloss_normal.png"),
    glossAo: loadLinear("sleeve_gloss_ao.png"),
  };
}

export type PremiumSleeveSlug =
  // Set A: 6 upgraded existing specialty store sleeves & flagship card back
  | "ruby_mirror_gloss"
  | "emerald_dual_matte"
  | "gunmetal_brass"
  | "prismatic_holo"
  | "gilded_foil_obsidian"
  | "spellwake_gilded_flagship"
  // Set B: 6 new premium collector sleeves
  | "celestial_astrolabe"
  | "blood_ruby_lacquer"
  | "obsidian_kintsugi"
  | "cathedral_stained"
  | "verdant_sanctuary"
  | "opaline_nacre";

export type PremiumSleeveFxMode = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;

export type PremiumSleeveMaterialConfig = {
  coat: number;
  coatRough: number;
  normalScale: number;
  sheen: number;
  sheenColor: number;
  fxMode: PremiumSleeveFxMode;
  stockHex: number;
  isMatte: boolean;
};

export const PREMIUM_SLEEVE_CONFIGS: Readonly<
  Record<PremiumSleeveSlug, PremiumSleeveMaterialConfig>
> = {
  // Set A: 6 upgraded existing specialty store sleeves & flagship card back
  ruby_mirror_gloss: {
    coat: 1.0,
    coatRough: 0.02,
    normalScale: 1.15,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 2,
    stockHex: 0x5c0a16,
    isMatte: false,
  },
  emerald_dual_matte: {
    coat: 0.1,
    coatRough: 0.3,
    normalScale: 1.25,
    sheen: 0.6,
    sheenColor: 0x266346,
    fxMode: 4,
    stockHex: 0x0d3320,
    isMatte: true,
  },
  gunmetal_brass: {
    coat: 0.36,
    coatRough: 0.14,
    normalScale: 1.3,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 6,
    stockHex: 0x242932,
    isMatte: true,
  },
  prismatic_holo: {
    coat: 1.0,
    coatRough: 0.02,
    normalScale: 1.15,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 8,
    stockHex: 0x111520,
    isMatte: false,
  },
  gilded_foil_obsidian: {
    coat: 0.12,
    coatRough: 0.28,
    normalScale: 1.2,
    sheen: 0.5,
    sheenColor: 0x353d5e,
    fxMode: 1,
    stockHex: 0x11141d,
    isMatte: true,
  },
  spellwake_gilded_flagship: {
    coat: 0.24,
    coatRough: 0.14,
    normalScale: 1.35,
    sheen: 0.45,
    sheenColor: 0x2d3c66,
    fxMode: 7,
    stockHex: 0x101420,
    isMatte: false,
  },
  // Set B: 6 new premium collector sleeves
  celestial_astrolabe: {
    coat: 0.14,
    coatRough: 0.28,
    normalScale: 1.15,
    sheen: 0.55,
    sheenColor: 0x3b4878,
    fxMode: 1,
    stockHex: 0x0e1220,
    isMatte: true,
  },
  blood_ruby_lacquer: {
    coat: 1.0,
    coatRough: 0.02,
    normalScale: 1.2,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 2,
    stockHex: 0x560914,
    isMatte: false,
  },
  obsidian_kintsugi: {
    coat: 0.52,
    coatRough: 0.08,
    normalScale: 1.35,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 1,
    stockHex: 0x16181f,
    isMatte: true,
  },
  cathedral_stained: {
    coat: 0.92,
    coatRough: 0.03,
    normalScale: 1.35,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 3,
    stockHex: 0x121520,
    isMatte: false,
  },
  verdant_sanctuary: {
    coat: 0.12,
    coatRough: 0.3,
    normalScale: 1.2,
    sheen: 0.6,
    sheenColor: 0x2f6b4f,
    fxMode: 4,
    stockHex: 0x0f3b24,
    isMatte: true,
  },
  opaline_nacre: {
    coat: 1.0,
    coatRough: 0.02,
    normalScale: 1.05,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 5,
    stockHex: 0x222938,
    isMatte: false,
  },
};

function patchPremiumSleeveOpticalShader(
  material: THREE.MeshPhysicalMaterial,
  slug: string,
  fxMode: PremiumSleeveFxMode,
  dynUniforms: Pick<DynamicFoilUniforms, "uTime">,
): void {
  material.customProgramCacheKey = () => `spellwake-premium-sleeve-${slug}-v1`;
  material.onBeforeCompile = (shader) => {
    shader.uniforms.uTime = dynUniforms.uTime;
    shader.uniforms.uFxMode = { value: fxMode };
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
varying vec2 vPsmUv;
varying vec3 vPsmWorldPos;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
vPsmUv = uv;
vPsmWorldPos = (modelMatrix * vec4(transformed, 1.0)).xyz;`,
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
uniform float uTime;
uniform int uFxMode;
varying vec2 vPsmUv;
varying vec3 vPsmWorldPos;
float psmHash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
vec3 psmThinFilm(float phase) {
  return 0.5 + 0.5 * cos(6.28318 * (phase + vec3(0.0, 0.33, 0.67)));
}`,
      )
      .replace(
        "#include <dithering_fragment>",
        `vec3 Vp = normalize(cameraPosition - vPsmWorldPos);
vec3 Np = normalize(vNormal);
float ndv = clamp(abs(dot(Np, Vp)), 0.0, 1.0);
float fres = pow(1.0 - ndv, 2.4);
float sweep = sin(vPsmUv.x * 6.0 + vPsmUv.y * 4.0 + uTime * 1.15 + ndv * 5.0);

vec2 gCell = floor(vPsmUv * vec2(180.0, 250.0));
float h1 = psmHash(gCell);
float glint = smoothstep(0.965, 0.999, h1) * pow(max(0.0, sin(h1 * 40.0 + uTime * 2.2 + ndv * 9.0)), 6.0);

if (uFxMode == 1) {
  float foilMask = smoothstep(0.45, 0.85, metalnessFactor);
  gl_FragColor.rgb += foilMask * vec3(1.0, 0.86, 0.45) * (0.14 * max(0.0, sweep) + 0.85 * glint);
} else if (uFxMode == 2) {
  float foilMask = smoothstep(0.45, 0.85, metalnessFactor);
  float gemMask = 1.0 - foilMask;
  gl_FragColor.rgb += gemMask * vec3(0.95, 0.08, 0.18) * (0.14 * fres + 0.08 * max(0.0, sweep));
  gl_FragColor.rgb += foilMask * vec3(1.0, 0.78, 0.68) * (0.14 * max(0.0, sweep) + 0.75 * glint);
} else if (uFxMode == 3) {
  float glassMask = 1.0 - smoothstep(0.28, 0.52, metalnessFactor);
  vec3 irid = psmThinFilm(ndv * 1.45 + vPsmUv.y * 0.45 + uTime * 0.08);
  gl_FragColor.rgb += glassMask * irid * (0.16 * fres + 0.10 * max(0.0, sweep));
} else if (uFxMode == 4) {
  float bronzeMask = smoothstep(0.42, 0.80, metalnessFactor);
  gl_FragColor.rgb += bronzeMask * vec3(0.95, 0.74, 0.44) * (0.12 * max(0.0, sweep) + 0.55 * glint);
  gl_FragColor.rgb += (1.0 - bronzeMask) * vec3(0.06, 0.24, 0.16) * (0.18 * fres);
} else if (uFxMode == 5) {
  vec3 pearl = psmThinFilm(ndv * 1.9 + vPsmUv.x * 0.55 + vPsmUv.y * 0.75 + uTime * 0.09);
  gl_FragColor.rgb += pearl * (0.20 * fres + 0.12 * (0.5 + 0.5 * sweep));
  gl_FragColor.rgb += smoothstep(0.65, 0.92, metalnessFactor) * vec3(0.95, 0.97, 1.0) * (0.65 * glint);
} else if (uFxMode == 6) {
  float brassMask = smoothstep(0.84, 0.94, metalnessFactor);
  float aniso = pow(max(0.0, sin(vPsmUv.y * 8.0 + ndv * 6.0 + uTime * 0.9)), 4.0);
  gl_FragColor.rgb += (1.0 - brassMask) * vec3(0.55, 0.62, 0.75) * (0.10 * aniso);
  gl_FragColor.rgb += brassMask * vec3(1.0, 0.84, 0.44) * (0.16 * max(0.0, sweep) + 0.85 * glint);
} else if (uFxMode == 7) {
  float foilMask = smoothstep(0.45, 0.85, metalnessFactor);
  float band1 = pow(max(0.0, sin(vPsmUv.x * 8.5 + vPsmUv.y * 5.5 - uTime * 1.85 + ndv * 7.0)), 4.0);
  float band2 = pow(max(0.0, sin(-vPsmUv.x * 6.0 + vPsmUv.y * 9.0 + uTime * 1.35 + ndv * 5.0)), 5.0);
  vec2 gCell2 = floor(vPsmUv * vec2(95.0, 132.0));
  float h2 = psmHash(gCell2);
  float bigSpark = smoothstep(0.935, 0.996, h2) * pow(max(0.0, sin(h2 * 52.0 + uTime * 3.1 + ndv * 11.0)), 5.0);
  vec3 champ = vec3(1.0, 0.94, 0.72);
  vec3 gold24 = vec3(1.0, 0.78, 0.24);
  gl_FragColor.rgb += foilMask * (gold24 * (0.26 + 0.42 * band1) + champ * (0.34 * band2));
  gl_FragColor.rgb += foilMask * (champ * 1.35 * glint + vec3(1.0, 0.97, 0.86) * 1.45 * bigSpark);
  float centerGlow = exp(-dot((vPsmUv - 0.5) * vec2(3.1, 2.5), (vPsmUv - 0.5) * vec2(3.1, 2.5)));
  gl_FragColor.rgb += (1.0 - foilMask) * vec3(0.42, 0.26, 0.06) * (0.14 * centerGlow * (0.7 + 0.3 * sin(uTime * 1.4)));
} else if (uFxMode == 8) {
  vec2 d = vPsmUv - 0.5;
  float ang = atan(d.y, d.x);
  float rad = length(d);
  vec3 holo = psmThinFilm(ndv * 2.2 + rad * 1.4 + ang * 0.16 + uTime * 0.14);
  float etchMask = smoothstep(0.55, 0.88, metalnessFactor);
  gl_FragColor.rgb += holo * (0.24 * fres + 0.22 * (0.5 + 0.5 * sweep)) * (0.45 + 0.85 * etchMask);
  gl_FragColor.rgb += etchMask * (0.4 + 0.6 * holo) * (0.85 * glint);
}
#include <dithering_fragment>`,
      );
  };
}

export type Sleeve3DFinishKind =
  | "midnight-default-matte"
  | "midnight-default-gloss"
  | "charcoal-default-matte"
  | "charcoal-default-gloss"
  | "solid-color-matte"
  | "solid-color-gloss"
  | "premium-pbr"
  | "patreon-procedural"
  | "clear-rigid-toploader"
  | "bare-card";

export type CardBack3DStyle =
  | CardBackPrint
  | "spellwake-midnight-default"
  | "spellwake-gilded-store"
  | "classic-magic"
  | PatreonTierSlug;

/** The studio and table share a paper finish. Each scene owns its textures. */
export function applyCardBackPrint(
  material: THREE.MeshPhysicalMaterial,
  print: CardBackPrint,
  loader: THREE.TextureLoader,
  own: (texture: THREE.Texture) => THREE.Texture,
): void {
  const paths = printPaths(print);
  const load = (path: string) => {
    const texture = own(loader.load(sleeveAssetBase + path));
    texture.anisotropy = 8;
    return texture;
  };
  material.color.setHex(0xffffff);
  material.map = load(paths.color);
  material.map.colorSpace = THREE.SRGBColorSpace;
  material.normalMap = load(paths.normal);
  material.normalScale.set(0.88, 0.88);
  material.roughnessMap = load(paths.roughness);
  material.roughness = 1;
  material.metalness = 0;
  material.clearcoat = paths.satin ? 0.075 : 0.015;
  material.clearcoatRoughness = 0.42;
  material.specularIntensity = 0.38;
  material.envMapIntensity = 0.4;
  material.needsUpdate = true;
}

export type Sleeve3DCameraPreset = "back" | "front" | "top-edge" | "side";

export type CosmeticSleeve3DSpec = {
  id: string;
  name: string;
  category:
    | "Free Default"
    | "Classic Color Sleeve"
    | "Store Sleeve"
    | "Store Card Back"
    | "Free Default Back"
    | "Patreon Sleeve"
    | "Patreon Card Back";
  price: string;
  finishKind: Sleeve3DFinishKind;
  premiumSlug?: PremiumSleeveSlug | undefined;
  patreonTier?: PatreonTierSlug | undefined;
  solidHex?: number | undefined;
  textureUrl?: string | undefined;
  defaultBackStyle?: CardBack3DStyle | undefined;
  notes: string;
};

export type MountCosmeticSleeve3DOptions = {
  container: HTMLElement;
  spec: CosmeticSleeve3DSpec;
  cardFaceUrl: string;
  cardBackStyle: CardBack3DStyle;
  magicBackUrl: string;
  cameraPreset: Sleeve3DCameraPreset;
  autoRotate: boolean;
  height: number;
  width?: number;
  /** Render the circular studio plinth beneath the sleeve. Default true. */
  showPedestal?: boolean;
  /** Gently tilt the 3D sleeve toward the pointer on hover so foil & PBR lighting react to cursor motion. */
  hoverTilt?: boolean;
  /** Tight centered framing for grid tile stills (no hero caption offset or zoom-out). */
  tileFraming?: boolean;
  /** Internal hook called once all TextureLoader assets for this mount finish loading. */
  onTexturesLoaded?: () => void;
};

export type CosmeticSleeve3DHandle = {
  setCameraPreset(preset: Sleeve3DCameraPreset): void;
  setAutoRotate(enabled: boolean): void;
  dispose(): void;
};

/**
 * Shared dynamic world-light & card-tangent uniforms updated every frame in `animate()`
 * so reflections, diffraction rainbows, and metallic micro-flake sparkles genuinely sweep
 * and react to the 3D room lighting as you drag, tilt, or rotate the card/sleeve!
 */
type DynamicFoilUniforms = {
  uTime: { value: number };
  uViewL1: { value: THREE.Vector3 };
  uViewL2: { value: THREE.Vector3 };
  uViewL3: { value: THREE.Vector3 };
  uViewT: { value: THREE.Vector3 };
  uViewB: { value: THREE.Vector3 };
};

function drawCanonicalSpellwakeLogo(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  scale: number,
  asMask = false,
  maskFill = "#ffffff",
): void {
  const mark = spellwakePaths();
  if (!mark) return;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.translate(-30, -35);

  const { upper, lower, upperEdge, lowerEdge } = mark;
  if (asMask) {
    ctx.fillStyle = maskFill;
    ctx.fill(upper, "evenodd");
    ctx.fill(lower, "evenodd");
    ctx.restore();
    return;
  }

  const upperGrad = ctx.createLinearGradient(23, 7, 47, 53);
  upperGrad.addColorStop(0, "#ffd686");
  upperGrad.addColorStop(0.4, "#ffbd5f");
  upperGrad.addColorStop(0.75, "#ef9c3c");
  upperGrad.addColorStop(1, "#dc973b");
  ctx.fillStyle = upperGrad;
  ctx.fill(upper, "evenodd");

  const lowerGrad = ctx.createLinearGradient(10, 19, 29, 59);
  lowerGrad.addColorStop(0, "#ffd98e");
  lowerGrad.addColorStop(0.34, "#f5b256");
  lowerGrad.addColorStop(0.66, "#ef9c3e");
  lowerGrad.addColorStop(1, "#d8822a");
  ctx.fillStyle = lowerGrad;
  ctx.fill(lower, "evenodd");

  const highlight = ctx.createLinearGradient(30, 5, 30, 65);
  highlight.addColorStop(0, "#fffdd2");
  highlight.addColorStop(0.52, "#ffe59f");
  highlight.addColorStop(1, "#ffc253");
  ctx.globalAlpha *= 0.55;
  ctx.fillStyle = highlight;
  ctx.fill(upperEdge);
  ctx.fill(lowerEdge);

  ctx.restore();
}

function createSpellwakeMidnightDefaultTexture(): {
  albedo: THREE.CanvasTexture;
  metallicMask: THREE.CanvasTexture;
  roughnessMask: THREE.CanvasTexture;
} {
  const w = 1024;
  const h = 1430;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d")!;

  const m = document.createElement("canvas");
  m.width = w;
  m.height = h;
  const mctx = m.getContext("2d")!;
  mctx.fillStyle = "#080808";
  mctx.fillRect(0, 0, w, h);

  const r = document.createElement("canvas");
  r.width = w;
  r.height = h;
  const rctx = r.getContext("2d")!;
  rctx.fillStyle = "#a8a8a8";
  rctx.fillRect(0, 0, w, h);

  const bg = ctx.createRadialGradient(
    w * 0.5,
    h * 0.48,
    90,
    w * 0.5,
    h * 0.5,
    h * 0.68,
  );
  bg.addColorStop(0, "#1c2944");
  bg.addColorStop(0.62, "#131d32");
  bg.addColorStop(1, "#0d1424");
  ctx.fillStyle = bg;
  ctx.fillRect(0, 0, w, h);

  const pad = 34;
  const radius = 34;
  ctx.strokeStyle = "rgba(205, 166, 94, 0.55)";
  ctx.lineWidth = 4;
  ctx.beginPath();
  ctx.roundRect(pad, pad, w - pad * 2, h - pad * 2, radius);
  ctx.stroke();

  ctx.strokeStyle = "rgba(116, 132, 162, 0.34)";
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.roundRect(pad + 14, pad + 14, w - (pad + 14) * 2, h - (pad + 14) * 2, 26);
  ctx.stroke();

  mctx.strokeStyle = "#808080";
  mctx.lineWidth = 5;
  mctx.beginPath();
  mctx.roundRect(pad, pad, w - pad * 2, h - pad * 2, radius);
  mctx.stroke();

  drawCanonicalSpellwakeLogo(ctx, w / 2, h / 2, 7.2, false);
  drawCanonicalSpellwakeLogo(mctx, w / 2, h / 2, 7.2, true, "#c8c8c8");
  drawCanonicalSpellwakeLogo(rctx, w / 2, h / 2, 7.2, true, "#4a4a4a");

  const albedo = new THREE.CanvasTexture(c);
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 8;
  const metallicMask = new THREE.CanvasTexture(m);
  metallicMask.colorSpace = THREE.NoColorSpace;
  const roughnessMask = new THREE.CanvasTexture(r);
  roughnessMask.colorSpace = THREE.NoColorSpace;
  return { albedo, metallicMask, roughnessMask };
}

/**
 * Seamless cohesive rigid polycarbonate Toploader 3D shell:
 * - ALL FOUR outer corners are smoothly radiused (subtle rounded top corners too, not sharp 90°!)
 * - Continuous single-piece extruded U-channel casing curving around bottom & top shoulders
 * - Wide straight open top card-insertion slot cleanly cut between `-ix` and `+ix`
 */
export function createSeamlessRigidToploaderGroup(
  trackGeo: <T extends THREE.BufferGeometry>(g: T) => T,
  trackMat: <T extends THREE.Material>(m: T) => T,
): THREE.Group {
  const group = new THREE.Group();
  const outerW = 2.82;
  const outerH = 3.84;
  const bottomOuterR = 0.13;
  const topOuterR = 0.085;
  const wallThick = 0.125;
  const innerW = outerW - wallThick * 2;
  const innerR = Math.max(0.05, bottomOuterR - 0.045);
  const depth = 0.068;

  const ox = outerW / 2;
  const oy = outerH / 2;
  const ix = innerW / 2;
  const bottomInnerY = -oy + wallThick;

  // Single continuous U-channel shape with radiused TOP-LEFT and TOP-RIGHT outer corners
  // AND smooth radiused bottom corners, leaving the flat center top slot open between -ix and +ix!
  const uShape = new THREE.Shape();
  uShape.moveTo(-ix, oy);
  uShape.lineTo(-ox + topOuterR, oy);
  uShape.quadraticCurveTo(-ox, oy, -ox, oy - topOuterR);
  uShape.lineTo(-ox, -oy + bottomOuterR);
  uShape.quadraticCurveTo(-ox, -oy, -ox + bottomOuterR, -oy);
  uShape.lineTo(ox - bottomOuterR, -oy);
  uShape.quadraticCurveTo(ox, -oy, ox, -oy + bottomOuterR);
  uShape.lineTo(ox, oy - topOuterR);
  uShape.quadraticCurveTo(ox, oy, ox - topOuterR, oy);
  uShape.lineTo(ix, oy);
  uShape.lineTo(ix, bottomInnerY + innerR);
  uShape.quadraticCurveTo(ix, bottomInnerY, ix - innerR, bottomInnerY);
  uShape.lineTo(-ix + innerR, bottomInnerY);
  uShape.quadraticCurveTo(-ix, bottomInnerY, -ix, bottomInnerY + innerR);
  uShape.closePath();

  const uFrameGeo = trackGeo(
    new THREE.ExtrudeGeometry(uShape, {
      depth: depth - 0.014,
      bevelEnabled: true,
      bevelThickness: 0.01,
      bevelSize: 0.009,
      bevelSegments: 4,
      curveSegments: 18,
      steps: 1,
    }),
  );
  uFrameGeo.translate(0, 0, -(depth - 0.014) / 2);

  const rimMat = trackMat(holderMaterial(true));
  const uFrameMesh = new THREE.Mesh(uFrameGeo, rimMat);
  uFrameMesh.renderOrder = 2;
  group.add(uFrameMesh);

  // Matching full outer silhouette with ALL FOUR outer corners smoothly radiused!
  const paneShape = new THREE.Shape();
  paneShape.moveTo(-ox + topOuterR, oy);
  paneShape.lineTo(ox - topOuterR, oy);
  paneShape.quadraticCurveTo(ox, oy, ox, oy - topOuterR);
  paneShape.lineTo(ox, -oy + bottomOuterR);
  paneShape.quadraticCurveTo(ox, -oy, ox - bottomOuterR, -oy);
  paneShape.lineTo(-ox + bottomOuterR, -oy);
  paneShape.quadraticCurveTo(-ox, -oy, -ox, -oy + bottomOuterR);
  paneShape.lineTo(-ox, oy - topOuterR);
  paneShape.quadraticCurveTo(-ox, oy, -ox + topOuterR, oy);
  paneShape.closePath();

  const paneGeo = trackGeo(
    createMappedFaceGeometry(paneShape, outerW, outerH, 18),
  );
  ensureUv2(paneGeo);
  const crystalMat = trackMat(holderMaterial(false));
  const frontPane = new THREE.Mesh(paneGeo, crystalMat);
  frontPane.position.z = depth / 2 + 0.002;
  frontPane.renderOrder = 3;
  group.add(frontPane);

  const backPane = new THREE.Mesh(paneGeo, crystalMat);
  backPane.rotation.y = Math.PI;
  backPane.position.z = -(depth / 2 + 0.002);
  backPane.renderOrder = 3;
  group.add(backPane);

  return group;
}

function cameraPoseForPreset(
  preset: Sleeve3DCameraPreset,
  aspect = 1,
): {
  pos: THREE.Vector3;
  target: THREE.Vector3;
} {
  const distScale =
    aspect < 0.95 ? Math.min(1.55, 1.0 / Math.max(0.62, aspect)) : 1.08;
  if (preset === "front") {
    return {
      pos: new THREE.Vector3(
        1.45 * distScale,
        0.55 * distScale,
        6.2 * distScale,
      ),
      target: new THREE.Vector3(0, 0, 0),
    };
  }
  if (preset === "top-edge") {
    return {
      pos: new THREE.Vector3(
        0.6 * distScale,
        3.2 * distScale,
        -3.2 * distScale,
      ),
      target: new THREE.Vector3(0, 1.45, 0),
    };
  }
  if (preset === "side") {
    return {
      pos: new THREE.Vector3(
        4.9 * distScale,
        0.45 * distScale,
        -2.1 * distScale,
      ),
      target: new THREE.Vector3(0, 0, 0),
    };
  }
  return {
    pos: new THREE.Vector3(
      -1.75 * distScale,
      0.65 * distScale,
      -6.2 * distScale,
    ),
    target: new THREE.Vector3(0, 0, 0),
  };
}

/**
 * Darken a solid sleeve hex pigment slightly for its inner/seam substrate.
 */
function shadeHex(hex: number, factor: number): number {
  const c = new THREE.Color(hex);
  c.multiplyScalar(factor);
  return c.getHex();
}

const PROCEDURAL_2D_CACHE = new Map<string, HTMLCanvasElement>();

function getCachedProceduralCanvas(key: "midnight"): HTMLCanvasElement {
  const existing = PROCEDURAL_2D_CACHE.get(key);
  if (existing) return existing;
  const pack = createSpellwakeMidnightDefaultTexture();
  const canvas = pack.albedo.image as HTMLCanvasElement;
  pack.albedo.dispose();
  pack.metallicMask.dispose();
  pack.roughnessMask.dispose();
  PROCEDURAL_2D_CACHE.set(key, canvas);
  return canvas;
}

function hexToCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

export type PaintCosmeticSleeve2DOptions = {
  magicBackUrl?: string | undefined;
  /** Draw 2D card clip & outer hairline border (default true for 2D UI tiles; set false for 3D UV texture maps). */
  drawBorder?: boolean | undefined;
  onReady?: (() => void) | undefined;
};

/**
 * Lightweight 2D canvas painter for any locked 3D sleeve or card back spec.
 * Used for fast zero-WebGL gallery tiles and live tabletop CanvasTexture generation.
 */
export function paintCosmeticSleeve2D(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  spec: CosmeticSleeve3DSpec,
  options?: PaintCosmeticSleeve2DOptions,
): () => void {
  let cancelled = false;
  const radius = Math.max(6, Math.min(width, height) * 0.065);
  const drawBorder = options?.drawBorder ?? true;

  const clipCard = (): void => {
    if (!drawBorder) return;
    ctx.beginPath();
    ctx.roundRect(1, 1, width - 2, height - 2, radius);
    ctx.clip();
  };

  const drawGlossOverlay = (strength: number): void => {
    const sheen = ctx.createLinearGradient(0, 0, width * 0.9, height * 0.85);
    sheen.addColorStop(0, `rgba(255, 255, 255, ${0.32 * strength})`);
    sheen.addColorStop(0.24, `rgba(255, 255, 255, ${0.09 * strength})`);
    sheen.addColorStop(0.42, "rgba(255, 255, 255, 0)");
    sheen.addColorStop(0.74, "rgba(0, 0, 0, 0)");
    sheen.addColorStop(1, `rgba(0, 0, 0, ${0.24 * strength})`);
    ctx.fillStyle = sheen;
    ctx.fillRect(0, 0, width, height);
  };

  const drawMatteOverlay = (): void => {
    const sheen = ctx.createLinearGradient(0, 0, width, height);
    sheen.addColorStop(0, "rgba(255, 255, 255, 0.08)");
    sheen.addColorStop(0.5, "rgba(255, 255, 255, 0)");
    sheen.addColorStop(1, "rgba(0, 0, 0, 0.22)");
    ctx.fillStyle = sheen;
    ctx.fillRect(0, 0, width, height);
  };

  const drawOuterBorder = (stroke: string, lw = 1.5): void => {
    if (!drawBorder) return;
    ctx.save();
    ctx.strokeStyle = stroke;
    ctx.lineWidth = lw;
    ctx.beginPath();
    ctx.roundRect(1, 1, width - 2, height - 2, radius);
    ctx.stroke();
    ctx.restore();
  };

  ctx.clearRect(0, 0, width, height);
  ctx.save();
  clipCard();

  const fk = spec.finishKind;
  const pressed =
    fk === "premium-pbr" ? specialtyFinish(spec.premiumSlug) : null;
  if (pressed || fk === "clear-rigid-toploader") {
    const img = new Image();
    ctx.fillStyle = "#101723";
    ctx.fillRect(0, 0, width, height);
    ctx.restore();
    img.onload = () => {
      if (cancelled) return;
      ctx.clearRect(0, 0, width, height);
      ctx.save();
      clipCard();
      ctx.drawImage(img, 0, 0, width, height);
      ctx.restore();
      options?.onReady?.();
    };
    img.onerror = () => {
      if (!cancelled) console.error("Unable to load cosmetic", spec.id, img.src);
    };
    img.src = (pressed?.path ?? `${sleeveAssetBase}cosmetics/sleeves/clear`) + ".webp";
    return () => {
      cancelled = true;
    };
  }
  if (fk === "midnight-default-matte" || fk === "midnight-default-gloss") {
    ctx.drawImage(getCachedProceduralCanvas("midnight"), 0, 0, width, height);
    if (fk === "midnight-default-gloss") drawGlossOverlay(1.0);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(222, 186, 114, 0.45)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "charcoal-default-matte" || fk === "charcoal-default-gloss") {
    const grad = ctx.createRadialGradient(
      width * 0.45,
      height * 0.35,
      width * 0.08,
      width * 0.5,
      height * 0.5,
      height * 0.72,
    );
    grad.addColorStop(
      0,
      fk === "charcoal-default-gloss" ? "#2c3240" : "#222630",
    );
    grad.addColorStop(1, "#11141a");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    if (fk === "charcoal-default-gloss") drawGlossOverlay(1.1);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(255, 255, 255, 0.22)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "solid-color-matte" || fk === "solid-color-gloss") {
    const baseHex = spec.solidHex ?? 0x88101c;
    const isGloss = fk === "solid-color-gloss";
    const grad = ctx.createRadialGradient(
      width * 0.42,
      height * 0.32,
      width * 0.08,
      width * 0.5,
      height * 0.52,
      height * 0.78,
    );
    grad.addColorStop(0, hexToCss(shadeHex(baseHex, isGloss ? 1.24 : 1.08)));
    grad.addColorStop(0.6, hexToCss(baseHex));
    grad.addColorStop(1, hexToCss(shadeHex(baseHex, 0.62)));
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    if (isGloss) drawGlossOverlay(1.15);
    else drawMatteOverlay();
    ctx.restore();
    drawOuterBorder("rgba(255, 255, 255, 0.28)");
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  if (fk === "bare-card") {
    const backStyle = spec.defaultBackStyle;
    if (!backStyle) throw new Error("Missing card back style for " + spec.id);
    if (isCardBackPrint(backStyle)) {
      ctx.restore();
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        if (cancelled) return;
        ctx.save();
        clipCard();
        ctx.drawImage(img, 0, 0, width, height);
        ctx.restore();
        options?.onReady?.();
      };
      img.onerror = () => {
        if (!cancelled) console.error("Unable to load card back", spec.id, img.src);
      };
      img.src = sleeveAssetBase + printPaths(backStyle).color;
      return () => {
        cancelled = true;
      };
    }
    if (backStyle === "spellwake-midnight-default") {
      ctx.drawImage(getCachedProceduralCanvas("midnight"), 0, 0, width, height);
      ctx.restore();
      drawOuterBorder("rgba(218, 182, 108, 0.48)");
      options?.onReady?.();
      return () => {
        cancelled = true;
      };
    }
    if (backStyle === "spellwake-gilded-store") {
      ctx.fillStyle = "#101420";
      ctx.fillRect(0, 0, width, height);
      ctx.restore();
      drawOuterBorder("rgba(255, 220, 128, 0.65)");
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        if (cancelled) return;
        ctx.clearRect(0, 0, width, height);
        ctx.save();
        clipCard();
        ctx.drawImage(img, 0, 0, width, height);
        drawGlossOverlay(0.42);
        ctx.restore();
        drawOuterBorder("rgba(255, 220, 128, 0.65)");
        options?.onReady?.();
      };
      img.onerror = () => {
        if (!cancelled) console.error("Unable to load cosmetic", spec.id, img.src);
      };
      img.src =
        `${sleeveAssetBase}materials/sleeves/premium/spellwake_gilded_flagship_albedo.png`;
      return () => {
        cancelled = true;
      };
    }
    if (isPatreonTierSlug(backStyle)) {
      const cfg = PATREON_SLEEVE_CONFIGS[backStyle];
      paintPatreonSurface2D(ctx, width, height, backStyle, "back", false);
      drawGlossOverlay(0.32);
      ctx.restore();
      drawOuterBorder(cfg.borderCss);
      options?.onReady?.();
      return () => {
        cancelled = true;
      };
    }
    // Classic Magic back image
    ctx.fillStyle = "#2b1c12";
    ctx.fillRect(0, 0, width, height);
    ctx.restore();
    drawOuterBorder("rgba(180, 140, 96, 0.45)");
    const rawUrl = options?.magicBackUrl;
    if (rawUrl) {
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => {
        if (cancelled) return;
        const off = document.createElement("canvas");
        off.width = width;
        off.height = height;
        const offCtx = off.getContext("2d", { willReadFrequently: true });
        if (offCtx) {
          offCtx.drawImage(img, 0, 0, width, height);
          cleanCardCornerWedges(offCtx, width, height);
        }
        ctx.clearRect(0, 0, width, height);
        ctx.save();
        clipCard();
        ctx.drawImage(offCtx ? off : img, 0, 0, width, height);
        ctx.restore();
        drawOuterBorder("rgba(180, 140, 96, 0.45)");
        options?.onReady?.();
      };
      img.onerror = () => {
        if (!cancelled) console.error("Unable to load cosmetic", spec.id, img.src);
      };
      img.src = rawUrl.includes("?") ? `${rawUrl}&cors=1` : `${rawUrl}?cors=1`;
    } else {
      throw new Error("Missing artwork URL for " + spec.id);
    }
    return () => {
      cancelled = true;
    };
  }

  if (fk === "patreon-procedural" && spec.patreonTier) {
    const cfg = PATREON_SLEEVE_CONFIGS[spec.patreonTier];
    paintPatreonSurface2D(
      ctx,
      width,
      height,
      spec.patreonTier,
      "sleeve",
      false,
    );
    if (cfg.isMatte) drawMatteOverlay();
    else drawGlossOverlay(0.72);
    ctx.restore();
    drawOuterBorder(cfg.borderCss);
    options?.onReady?.();
    return () => {
      cancelled = true;
    };
  }

  // Premium 1K PBR collector sleeves (`premium-pbr`)
  const premiumCfg =
    fk === "premium-pbr" && spec.premiumSlug
      ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug]
      : null;
  ctx.fillStyle = premiumCfg ? hexToCss(premiumCfg.stockHex) : "#121318";
  ctx.fillRect(0, 0, width, height);
  ctx.restore();
  drawOuterBorder("rgba(218, 190, 126, 0.35)");

  const thumbUrl =
    spec.textureUrl ??
    (fk === "premium-pbr" && spec.premiumSlug
      ? `${sleeveAssetBase}materials/sleeves/premium/${spec.premiumSlug}_albedo.png`
      : null);

  if (thumbUrl) {
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.onload = () => {
      if (cancelled) return;
      ctx.clearRect(0, 0, width, height);
      ctx.save();
      clipCard();
      ctx.drawImage(img, 0, 0, width, height);
      if (premiumCfg && !premiumCfg.isMatte) {
        drawGlossOverlay(0.55);
      } else {
        drawMatteOverlay();
      }
      ctx.restore();
      drawOuterBorder("rgba(218, 190, 126, 0.42)");
      options?.onReady?.();
    };
    img.onerror = () => {
      if (!cancelled) console.error("Unable to load cosmetic", spec.id, img.src);
    };
    img.src = thumbUrl;
  } else {
    options?.onReady?.();
  }

  return () => {
    cancelled = true;
  };
}

export function applyCollectorPbr(
  mat: THREE.MeshPhysicalMaterial,
  slug: PremiumSleeveSlug,
  loader: THREE.TextureLoader,
  trackTex: <T extends THREE.Texture>(texture: T) => T,
  dynUniforms: Pick<DynamicFoilUniforms, "uTime">,
): void {
  const cfg = PREMIUM_SLEEVE_CONFIGS[slug];
  const base = `${sleeveAssetBase}materials/sleeves/premium/${slug}`;
  const loadPremiumMap = (
    suffix: string,
    isColor: boolean,
  ): THREE.Texture => {
    const tex = loader.load(`${base}_${suffix}.png`);
    tex.colorSpace = isColor ? THREE.SRGBColorSpace : THREE.NoColorSpace;
    tex.anisotropy = 8;
    tex.generateMipmaps = true;
    tex.minFilter = THREE.LinearMipmapLinearFilter;
    tex.magFilter = THREE.LinearFilter;
    return trackTex(tex);
  };
  mat.color.setHex(0xffffff);
  mat.map = loadPremiumMap("albedo", true);
  mat.normalMap = loadPremiumMap("normal", false);
  mat.normalScale = new THREE.Vector2(cfg.normalScale, cfg.normalScale);
  mat.metalnessMap = loadPremiumMap("metallic", false);
  mat.roughnessMap = loadPremiumMap("roughness", false);
  mat.aoMap = loadPremiumMap("ao", false);
  mat.aoMapIntensity = 0.85;
  mat.metalness = 1.0;
  mat.roughness = 1.0;
  mat.clearcoat = cfg.coat;
  mat.clearcoatRoughness = cfg.coatRough;
  mat.sheen = cfg.sheen;
  mat.sheenRoughness = 0.45;
  mat.sheenColor = new THREE.Color(cfg.sheenColor);
  mat.envMapIntensity = 1.15;
  patchPremiumSleeveOpticalShader(mat, slug, cfg.fxMode, dynUniforms);
  mat.needsUpdate = true;
}

export function mountCosmeticSleeve3D(
  options: MountCosmeticSleeve3DOptions,
): CosmeticSleeve3DHandle {
  const { container, spec, cardFaceUrl, cardBackStyle, magicBackUrl, height } =
    options;

  let autoRotate = options.autoRotate;
  let activePreset: Sleeve3DCameraPreset = options.cameraPreset;
  let userInteracted = false;
  let cameraGoal: { pos: THREE.Vector3; target: THREE.Vector3 } | null = null;
  let disposed = false;

  const resolvePresetPose = (
    preset: Sleeve3DCameraPreset,
    aspect: number,
  ): { pos: THREE.Vector3; target: THREE.Vector3 } => {
    if (options.tileFraming) {
      return {
        pos: new THREE.Vector3(-0.85, 0.16, -6.35).multiplyScalar(
          spec.finishKind === "clear-rigid-toploader"
            ? 1.13
            : specialtyFinish(spec.premiumSlug)
              ? 1.06
              : 1,
        ),
        target: new THREE.Vector3(0, 0, 0),
      };
    }
    const pose = cameraPoseForPreset(preset, aspect);
    if (options.showPedestal === false) {
      pose.pos.multiplyScalar(1.36);
      pose.target.y -= 0.28;
      pose.pos.y -= 0.14;
    }
    return pose;
  };

  let curWidth = Math.max(120, options.width || container.clientWidth || 320);
  let curHeight = Math.max(120, container.clientHeight || height);
  if (!sharedWebGLStudio.getRenderer()) {
    console.error("WebGL is unavailable for sleeve preview", spec.id);
    return { setCameraPreset() {}, setAutoRotate() {}, dispose() {} };
  }
  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";
  displayCanvas.style.touchAction = "none";
  container.replaceChildren(displayCanvas);

  const scene = new THREE.Scene();
  const sharedEnv = sharedWebGLStudio.getEnvironment("foil");
  if (sharedEnv) scene.environment = sharedEnv;
  scene.environmentIntensity = 1.35;

  const initialPose = resolvePresetPose(
    options.cameraPreset,
    curWidth / curHeight,
  );
  const camera = new THREE.PerspectiveCamera(34, curWidth / curHeight, 0.1, 40);
  camera.position.copy(initialPose.pos);

  const controls = new OrbitControls(camera, displayCanvas);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.minDistance = 2.4;
  controls.maxDistance = 18.0;
  controls.target.copy(initialPose.target);
  controls.update();

  const stopTween = (): void => {
    userInteracted = true;
    cameraGoal = null;
  };
  controls.addEventListener("start", stopTween);

  scene.add(new THREE.HemisphereLight(0xf6eedf, 0x0d121c, 0.68));
  const worldLightPos1 = new THREE.Vector3(-3.2, 4.4, -4.6);
  const worldLightPos2 = new THREE.Vector3(3.4, 3.0, 4.5);
  const worldLightPos3 = new THREE.Vector3(2.8, 3.8, -3.4);

  const keyLight = new THREE.DirectionalLight(0xfff1d6, 2.5);
  keyLight.position.copy(worldLightPos1);
  keyLight.castShadow = true;
  keyLight.shadow.mapSize.set(1024, 1024);
  scene.add(keyLight);

  const frontFill = new THREE.DirectionalLight(0xd7e7ff, 1.55);
  frontFill.position.copy(worldLightPos2);
  scene.add(frontFill);

  const rimLight = new THREE.DirectionalLight(0xffe09a, 1.55);
  rimLight.position.copy(worldLightPos3);
  scene.add(rimLight);

  const dynUniforms: DynamicFoilUniforms = {
    uTime: { value: 0 },
    uViewL1: { value: worldLightPos1.clone().normalize() },
    uViewL2: { value: worldLightPos2.clone().normalize() },
    uViewL3: { value: worldLightPos3.clone().normalize() },
    uViewT: { value: new THREE.Vector3(1, 0, 0) },
    uViewB: { value: new THREE.Vector3(0, 1, 0) },
  };
  const mountStartMs = performance.now();

  const disposableTextures: THREE.Texture[] = [];
  const disposableGeometries: THREE.BufferGeometry[] = [];
  const disposableMaterials: THREE.Material[] = [];

  const trackTex = <T extends THREE.Texture>(t: T): T => {
    disposableTextures.push(t);
    return t;
  };
  const trackGeo = <T extends THREE.BufferGeometry>(g: T): T => {
    disposableGeometries.push(g);
    return g;
  };
  const trackMat = <T extends THREE.Material>(m: T): T => {
    disposableMaterials.push(m);
    return m;
  };

  if (options.showPedestal !== false) {
    const plinth = new THREE.Mesh(
      trackGeo(new THREE.CylinderGeometry(3.2, 3.4, 0.1, 48)),
      trackMat(
        new THREE.MeshStandardMaterial({
          color: 0x05070c,
          roughness: 0.92,
          metalness: 0.04,
        }),
      ),
    );
    plinth.position.y = -2.14;
    plinth.receiveShadow = true;
    scene.add(plinth);
  }

  const root = new THREE.Group();
  scene.add(root);

  let targetHoverX = 0;
  let targetHoverY = 0;
  let isDragging = false;
  const onPointerDown = (): void => {
    isDragging = true;
  };
  const onPointerUp = (): void => {
    isDragging = false;
  };
  const onPointerMove = (event: PointerEvent): void => {
    if (!options.hoverTilt || isDragging) return;
    const rect = displayCanvas.getBoundingClientRect();
    const nx = (event.clientX - rect.left) / Math.max(1, rect.width) - 0.5;
    const ny = (event.clientY - rect.top) / Math.max(1, rect.height) - 0.5;
    // Camera faces the back (-Z) when cameraPreset === "back", so invert X sign for intuitive follow.
    targetHoverY = -nx * 0.42;
    targetHoverX = -ny * 0.28;
  };
  let activeUntilMs = performance.now() + 900;
  let orbitDragging = false;
  const bumpActive = (ms = 650): void => {
    activeUntilMs = Math.max(activeUntilMs, performance.now() + ms);
    sharedWebGLStudio.wake();
  };

  const onPointerLeave = (): void => {
    targetHoverX = 0;
    targetHoverY = 0;
    isDragging = false;
    bumpActive(650);
  };
  if (options.hoverTilt) {
    displayCanvas.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("pointerup", onPointerUp);
    displayCanvas.addEventListener("pointermove", onPointerMove);
    displayCanvas.addEventListener("pointerleave", onPointerLeave);
  }

  const loadingManager = new THREE.LoadingManager();
  let texturesLoaded = false;
  let failed = false;
  loadingManager.onError = (url) => {
    failed = true;
    if (!disposed) console.error("Unable to load sleeve preview", spec.id, url);
  };
  let compiled = false;
  let notifiedTexturesReady = false;
  const notifyTexturesIfReady = (): void => {
    if (disposed || failed || notifiedTexturesReady || !texturesLoaded || !compiled) {
      return;
    }
    notifiedTexturesReady = true;
    bumpActive(350);
    options.onTexturesLoaded?.();
  };
  loadingManager.onLoad = () => {
    if (disposed) return;
    texturesLoaded = true;
    notifyTexturesIfReady();
  };
  const loader = new THREE.TextureLoader(loadingManager);
  loader.setCrossOrigin("anonymous");
  const pressed =
    spec.finishKind === "premium-pbr"
      ? specialtyFinish(spec.premiumSlug)
      : null;
  const loadPanel = (url: string) => {
    const tex = trackTex(loader.load(url));
    tex.anisotropy = 8;
    return tex;
  };

  // 1. REAL 3D CARD INSIDE (flat smooth cardstock on BOTH front and back)
  const cardShape = createCardSilhouette(CARD_WIDTH, CARD_HEIGHT, 0.12);
  const cardStock = new THREE.Mesh(
    trackGeo(createCardStockGeometry(cardShape)),
    trackMat(
      new THREE.MeshStandardMaterial({ color: 0x16181f, roughness: 0.6 }),
    ),
  );
  cardStock.castShadow = true;
  root.add(cardStock);

  const cardFaceGeo = trackGeo(
    createMappedFaceGeometry(cardShape, CARD_WIDTH, CARD_HEIGHT, 14),
  );
  ensureUv2(cardFaceGeo);
  const cardFrontMat = trackMat(
    new THREE.MeshStandardMaterial({
      color: 0xffffff,
      roughness: 0.34,
      metalness: 0.04,
    }),
  );
  const corsCardFaceUrl = cardFaceUrl.includes("?")
    ? `${cardFaceUrl}&cors=1`
    : `${cardFaceUrl}?cors=1`;
  loader.load(corsCardFaceUrl, (rawTex: THREE.Texture) => {
    if (disposed) {
      rawTex.dispose();
      return;
    }
    const tex = cleanThreeTextureCorners(rawTex);
    tex.colorSpace = THREE.SRGBColorSpace;
    tex.anisotropy = 8;
    trackTex(tex);
    cardFrontMat.map = tex;
    cardFrontMat.needsUpdate = true;
    bumpActive(350);
  });
  const cardFrontMesh = new THREE.Mesh(cardFaceGeo, cardFrontMat);
  cardFrontMesh.position.z = 0.0072 * CARD_THICKNESS_SCALE + 0.002;
  root.add(cardFrontMesh);

  const cardBackMat = trackMat(
    new THREE.MeshPhysicalMaterial({
      color: 0xffffff,
      roughness: 0.34,
      metalness: 0.04,
      clearcoat: 0.16,
      clearcoatRoughness: 0.28,
      envMapIntensity: 1.1,
    }),
  );

  const effectiveBackStyle: CardBack3DStyle =
    spec.finishKind === "bare-card" && spec.defaultBackStyle
      ? spec.defaultBackStyle
      : cardBackStyle;

  if (isCardBackPrint(effectiveBackStyle)) {
    applyCardBackPrint(cardBackMat, effectiveBackStyle, loader, trackTex);
  } else if (effectiveBackStyle === "classic-magic") {
    const corsMagicUrl = magicBackUrl.includes("?")
      ? `${magicBackUrl}&cors=1`
      : `${magicBackUrl}?cors=1`;
    loader.load(corsMagicUrl, (rawTex: THREE.Texture) => {
      if (disposed) {
        rawTex.dispose();
        return;
      }
      const tex = cleanThreeTextureCorners(rawTex);
      tex.colorSpace = THREE.SRGBColorSpace;
      tex.anisotropy = 8;
      trackTex(tex);
      cardBackMat.map = tex;
      cardBackMat.needsUpdate = true;
      bumpActive(350);
    });
  } else if (effectiveBackStyle === "spellwake-gilded-store") {
    applyCollectorPbr(cardBackMat, "spellwake_gilded_flagship", loader, trackTex, dynUniforms);
  } else if (isPatreonTierSlug(effectiveBackStyle)) {
    const cfg = PATREON_SLEEVE_CONFIGS[effectiveBackStyle];
    const { albedo, metallicMask, roughnessMask } = createPatreonPbrTextures(
      effectiveBackStyle,
      "back",
    );
    trackTex(albedo);
    trackTex(metallicMask);
    trackTex(roughnessMask);
    cardBackMat.map = albedo;
    cardBackMat.metalnessMap = metallicMask;
    cardBackMat.roughnessMap = roughnessMask;
    cardBackMat.metalness = 0.85;
    cardBackMat.roughness = 0.85;
    cardBackMat.clearcoat = 0.24;
    cardBackMat.clearcoatRoughness = 0.22;
    cardBackMat.sheen = cfg.sheen * 0.5;
    cardBackMat.sheenRoughness = 0.45;
    cardBackMat.sheenColor = new THREE.Color(cfg.sheenColor);
    cardBackMat.envMapIntensity = 1.25;
    patchPremiumSleeveOpticalShader(
      cardBackMat,
      `${effectiveBackStyle}-back`,
      cfg.fxMode,
      dynUniforms,
    );
    cardBackMat.needsUpdate = true;
  } else if (spec.finishKind === "clear-rigid-toploader") {
    cardBackMat.map = loadPanel(`${sleeveAssetBase}cosmetics/sleeves/clear.svg`);
    cardBackMat.map.colorSpace = THREE.SRGBColorSpace;
    cardBackMat.roughness = 0.8;
    cardBackMat.envMapIntensity = 0.22;
    cardBackMat.clearcoat = 0;
  } else {
    const { albedo, metallicMask, roughnessMask } =
      createSpellwakeMidnightDefaultTexture();
    trackTex(albedo);
    trackTex(metallicMask);
    trackTex(roughnessMask);
    cardBackMat.map = albedo;
    cardBackMat.metalnessMap = metallicMask;
    cardBackMat.roughnessMap = roughnessMask;
    cardBackMat.metalness = 0.42;
    cardBackMat.roughness = 0.54;
    cardBackMat.clearcoat = 0.22;
    cardBackMat.clearcoatRoughness = 0.28;
    cardBackMat.needsUpdate = true;
  }

  const cardBackMesh = new THREE.Mesh(cardFaceGeo, cardBackMat);
  cardBackMesh.rotation.y = Math.PI;
  cardBackMesh.position.z = -(0.0072 * CARD_THICKNESS_SCALE + 0.002);
  root.add(cardBackMesh);

  // 2. REAL 3D SLEEVE SHELL
  if (spec.finishKind === "clear-rigid-toploader") {
    const toploader = createSeamlessRigidToploaderGroup(trackGeo, trackMat);
    root.add(toploader);
  } else if (spec.finishKind !== "bare-card") {
    const sleeveShape = createCardSilhouette(
      SLEEVE_WIDTH,
      SLEEVE_HEIGHT,
      SLEEVE_CORNER_RADIUS,
    );
    const contour = sleeveShape.getPoints(32);
    const panelScaleX = 2.52 / SLEEVE_WIDTH;
    const panelScaleY = (3.55 + SLEEVE_HEIGHT) / 2 / SLEEVE_HEIGHT;
    const panelOffsetY = (SLEEVE_HEIGHT - 3.55) / 4;
    const backZ = -0.017;
    const frontZ = 0.015;

    const filmFaceGeo = trackGeo(
      createMappedFaceGeometry(sleeveShape, SLEEVE_WIDTH, SLEEVE_HEIGHT, 20),
    );
    ensureUv2(filmFaceGeo);
    filmFaceGeo.scale(panelScaleX, panelScaleY, 1);
    filmFaceGeo.translate(0, panelOffsetY, 0);

    const filmStockGeo = trackGeo(
      new THREE.ExtrudeGeometry(sleeveShape, {
        depth: 0.005,
        bevelEnabled: false,
        curveSegments: 16,
        steps: 1,
      }),
    );
    filmStockGeo.translate(0, 0, -0.0155);
    filmStockGeo.scale(panelScaleX * 0.996, panelScaleY * 0.996, 1);
    filmStockGeo.translate(0, panelOffsetY, 0);

    const pinchedSeamGeo = trackGeo(
      createPressedSleeveSeam(contour, {
        panelScaleX,
        panelScaleY,
        panelOffsetY,
        backZ,
        frontZ,
        sealThickness: 0.0018,
        openingY: SLEEVE_HEIGHT / 2 - 0.0001,
      }),
    );

    const premiumCfg =
      spec.finishKind === "premium-pbr" && spec.premiumSlug
        ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug]
        : null;
    const patreonCfg =
      spec.finishKind === "patreon-procedural" && spec.patreonTier
        ? PATREON_SLEEVE_CONFIGS[spec.patreonTier]
        : null;

    const isMatte =
      spec.finishKind === "midnight-default-matte" ||
      spec.finishKind === "charcoal-default-matte" ||
      spec.finishKind === "solid-color-matte" ||
      Boolean(premiumCfg?.isMatte) ||
      Boolean(patreonCfg?.isMatte);

    const solidPigment = spec.solidHex ?? 0x88101c;

    const stockColor =
      spec.finishKind === "solid-color-matte" ||
      spec.finishKind === "solid-color-gloss"
        ? shadeHex(solidPigment, 0.72)
        : premiumCfg
          ? premiumCfg.stockHex
          : patreonCfg
            ? patreonCfg.stockHex
            : spec.finishKind === "midnight-default-matte" ||
                spec.finishKind === "midnight-default-gloss"
              ? 0x111a2e
              : 0x15171d;

    const sleeveStockMesh = new THREE.Mesh(
      filmStockGeo,
      trackMat(
        new THREE.MeshStandardMaterial({
          color: stockColor,
          roughness: isMatte ? 0.65 : 0.22,
          metalness: 0.06,
        }),
      ),
    );
    sleeveStockMesh.castShadow = true;
    root.add(sleeveStockMesh);

    const seamMesh = new THREE.Mesh(
      pinchedSeamGeo,
      trackMat(
        new THREE.MeshPhysicalMaterial({
          color: stockColor,
          roughness: isMatte ? 0.42 : 0.14,
          metalness: 0.06,
          clearcoat: isMatte ? 0.25 : 0.92,
          clearcoatRoughness: isMatte ? 0.35 : 0.06,
          specularIntensity: 0.72,
          envMapIntensity: 1.25,
          side: THREE.DoubleSide,
        }),
      ),
    );
    seamMesh.castShadow = true;
    root.add(seamMesh);

    const innerLinerGeo = trackGeo(filmFaceGeo.clone());
    const innerLinerMesh = new THREE.Mesh(
      innerLinerGeo,
      trackMat(
        new THREE.MeshStandardMaterial({
          color: patreonCfg
            ? patreonCfg.innerLinerHex
            : isMatte
              ? 0x07080b
              : stockColor,
          roughness: 0.82,
        }),
      ),
    );
    innerLinerMesh.position.z = backZ + 0.004;
    root.add(innerLinerMesh);

    const frontFilmMesh = new THREE.Mesh(
      filmFaceGeo,
      trackMat(
        new THREE.MeshPhysicalMaterial(
          isMatte
            ? {
                color: 0xffffff,
                transparent: true,
                opacity: 0.16,
                roughness: 0.18,
                metalness: 0.0,
                clearcoat: 0.55,
                clearcoatRoughness: 0.12,
                specularIntensity: 0.9,
                envMapIntensity: 1.15,
                depthWrite: false,
              }
            : {
                color: 0xffffff,
                transparent: true,
                opacity: 0.13,
                roughness: 0.07,
                metalness: 0.0,
                clearcoat: 1.0,
                clearcoatRoughness: 0.04,
                specularIntensity: 0.95,
                envMapIntensity: 1.2,
                depthWrite: false,
              },
        ),
      ),
    );
    frontFilmMesh.position.z = frontZ;
    frontFilmMesh.renderOrder = 1;
    root.add(frontFilmMesh);

    let backPanel: THREE.Material;
    if (pressed) {
      backPanel = trackMat(
        specialtyMaterial(
          pressed.mode,
          loadPanel(pressed.path + ".svg"),
          loadPanel(pressed.path + ".png"),
        ),
      );
    } else {
      const sleeveMaps = loadApprovedSleevePbrMaps(loader, trackTex);
      const backMat = trackMat(
        new THREE.MeshPhysicalMaterial({
          color: 0xffffff,
          roughness: isMatte ? 1.0 : 0.06,
          metalness: isMatte ? 0.0 : 0.03,
          clearcoat: isMatte ? 0.08 : 1.0,
          clearcoatRoughness: isMatte ? 0.34 : 0.02,
          envMapIntensity: isMatte ? 0.52 : 2.05,
        }),
      );

      if (spec.finishKind === "midnight-default-matte") {
        const { albedo, metallicMask } =
          createSpellwakeMidnightDefaultTexture();
        trackTex(albedo);
        trackTex(metallicMask);
        backMat.map = albedo;
        backMat.metalnessMap = metallicMask;
        backMat.metalness = 0.52;
        backMat.roughness = 0.88;
        backMat.normalMap = sleeveMaps.matteNormal;
        backMat.normalScale = new THREE.Vector2(0.34, 0.34);
        backMat.roughnessMap = sleeveMaps.matteRoughness;
        backMat.aoMap = sleeveMaps.matteAo;
        backMat.aoMapIntensity = 0.45;
        backMat.clearcoat = 0.0;
        backMat.sheen = 0.0;
        backMat.ior = 1.5;
        backMat.specularIntensity = 0.92;
        backMat.envMapIntensity = 1.15;
      } else if (spec.finishKind === "midnight-default-gloss") {
        const { albedo, metallicMask } =
          createSpellwakeMidnightDefaultTexture();
        trackTex(albedo);
        trackTex(metallicMask);
        backMat.map = albedo;
        backMat.metalnessMap = metallicMask;
        backMat.metalness = 0.42;
        backMat.roughness = 0.06;
        backMat.normalMap = sleeveMaps.glossNormal;
        backMat.normalScale = new THREE.Vector2(0.55, 0.55);
        backMat.aoMap = sleeveMaps.glossAo;
        backMat.aoMapIntensity = 0.85;
        backMat.clearcoat = 1.0;
        backMat.clearcoatRoughness = 0.02;
        backMat.ior = 1.52;
        backMat.specularIntensity = 1.0;
        backMat.envMapIntensity = 2.15;
      } else if (spec.finishKind === "charcoal-default-matte") {
        backMat.color.setHex(0x11141a);
        backMat.roughness = 0.86;
        backMat.metalness = 0.04;
        backMat.normalMap = sleeveMaps.matteNormal;
        backMat.normalScale = new THREE.Vector2(0.34, 0.34);
        backMat.roughnessMap = sleeveMaps.matteRoughness;
        backMat.aoMap = sleeveMaps.matteAo;
        backMat.aoMapIntensity = 0.45;
        backMat.clearcoat = 0.0;
        backMat.sheen = 0.0;
        backMat.ior = 1.5;
        backMat.specularIntensity = 0.92;
        backMat.envMapIntensity = 1.18;
      } else if (spec.finishKind === "charcoal-default-gloss") {
        backMat.color.setHex(0x1b1e26);
        backMat.roughness = 0.06;
        backMat.metalness = 0.03;
        backMat.normalMap = sleeveMaps.glossNormal;
        backMat.normalScale = new THREE.Vector2(0.55, 0.55);
        backMat.aoMap = sleeveMaps.glossAo;
        backMat.aoMapIntensity = 0.85;
        backMat.clearcoat = 1.0;
        backMat.clearcoatRoughness = 0.02;
        backMat.ior = 1.52;
        backMat.specularIntensity = 1.0;
        backMat.envMapIntensity = 2.15;
      } else if (spec.finishKind === "solid-color-matte") {
        backMat.color.setHex(solidPigment);
        backMat.roughness = 0.88;
        backMat.metalness = 0.03;
        backMat.normalMap = sleeveMaps.matteNormal;
        backMat.normalScale = new THREE.Vector2(0.34, 0.34);
        backMat.roughnessMap = sleeveMaps.matteRoughness;
        backMat.aoMap = sleeveMaps.matteAo;
        backMat.aoMapIntensity = 0.45;
        backMat.clearcoat = 0.0;
        backMat.sheen = 0.0;
        backMat.ior = 1.5;
        backMat.specularIntensity = 0.92;
        backMat.envMapIntensity = 1.15;
      } else if (spec.finishKind === "solid-color-gloss") {
        backMat.color.setHex(solidPigment);
        backMat.roughness = 0.06;
        backMat.metalness = 0.03;
        backMat.normalMap = sleeveMaps.glossNormal;
        backMat.normalScale = new THREE.Vector2(0.55, 0.55);
        backMat.aoMap = sleeveMaps.glossAo;
        backMat.aoMapIntensity = 0.85;
        backMat.clearcoat = 1.0;
        backMat.clearcoatRoughness = 0.02;
        backMat.ior = 1.52;
        backMat.specularIntensity = 1.0;
        backMat.envMapIntensity = 2.15;
      } else if (
        spec.finishKind === "premium-pbr" &&
        spec.premiumSlug &&
        premiumCfg
      ) {
        applyCollectorPbr(backMat, spec.premiumSlug, loader, trackTex, dynUniforms);
      } else if (
        spec.finishKind === "patreon-procedural" &&
        spec.patreonTier &&
        patreonCfg
      ) {
        const { albedo, metallicMask, roughnessMask } =
          createPatreonPbrTextures(spec.patreonTier, "sleeve");
        trackTex(albedo);
        trackTex(metallicMask);
        trackTex(roughnessMask);
        backMat.color.setHex(0xffffff);
        backMat.map = albedo;
        backMat.metalnessMap = metallicMask;
        backMat.roughnessMap = roughnessMask;
        backMat.normalMap = patreonCfg.isMatte
          ? sleeveMaps.matteNormal
          : sleeveMaps.glossNormal;
        backMat.normalScale = new THREE.Vector2(
          patreonCfg.isMatte ? 0.55 : 0.45,
          patreonCfg.isMatte ? 0.55 : 0.45,
        );
        backMat.aoMap = patreonCfg.isMatte
          ? sleeveMaps.matteAo
          : sleeveMaps.glossAo;
        backMat.aoMapIntensity = 0.85;
        backMat.metalness = 0.92;
        backMat.roughness = 0.95;
        backMat.clearcoat = patreonCfg.coat;
        backMat.clearcoatRoughness = patreonCfg.coatRough;
        backMat.sheen = patreonCfg.sheen;
        backMat.sheenRoughness = 0.45;
        backMat.sheenColor = new THREE.Color(patreonCfg.sheenColor);
        backMat.envMapIntensity = 1.2;
        patchPremiumSleeveOpticalShader(
          backMat,
          `${spec.patreonTier}-sleeve`,
          patreonCfg.fxMode,
          dynUniforms,
        );
        backMat.needsUpdate = true;
      }

      backPanel = backMat;
    }
    const sleeveBackMesh = new THREE.Mesh(filmFaceGeo, backPanel);
    sleeveBackMesh.rotation.y = Math.PI;
    sleeveBackMesh.position.z = backZ - 0.0006;
    root.add(sleeveBackMesh);
  }

  const tmpL1 = new THREE.Vector3();
  const tmpL2 = new THREE.Vector3();
  const tmpL3 = new THREE.Vector3();
  const tmpT = new THREE.Vector3();
  const tmpB = new THREE.Vector3();
  const worldToViewMat = new THREE.Matrix3();
  const cardWorldMat = new THREE.Matrix3();

  const liveId = `sleeve-stage:${spec.id}:${Math.random().toString(36).slice(2)}`;
  const onControlsStart = (): void => {
    orbitDragging = true;
    if (!options.tileFraming) sharedWebGLStudio.setInteracting(liveId, true);
    bumpActive(600);
  };
  const onControlsEnd = (): void => {
    orbitDragging = false;
    if (!options.tileFraming) sharedWebGLStudio.setInteracting(liveId, false);
    bumpActive(600);
  };
  const onControlsChange = (): void => bumpActive(450);
  controls.addEventListener("start", onControlsStart);
  controls.addEventListener("end", onControlsEnd);
  controls.addEventListener("change", onControlsChange);
  const onCanvasInteract = (): void => bumpActive(650);
  displayCanvas.addEventListener("pointermove", onCanvasInteract);
  displayCanvas.addEventListener("pointerdown", onCanvasInteract);
  displayCanvas.addEventListener("wheel", onCanvasInteract, { passive: true });

  const initRenderer = sharedWebGLStudio.getRenderer();
  if (initRenderer && typeof initRenderer.compileAsync === "function") {
    void initRenderer.compileAsync(scene, camera).then(
      () => {
        if (disposed) return;
        compiled = true;
        bumpActive(450);
        notifyTexturesIfReady();
      },
      () => {
        if (disposed) return;
        compiled = true;
        bumpActive(450);
        notifyTexturesIfReady();
      },
    );
  } else {
    compiled = true;
    notifyTexturesIfReady();
  }

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: liveId,
    isActive: () => {
      if (disposed || !compiled) return false;
      if (
        !options.tileFraming &&
        typeof document !== "undefined" &&
        document.hidden
      ) {
        return false;
      }
      if (orbitDragging || autoRotate || cameraGoal !== null) return true;
      if (
        options.hoverTilt &&
        (Math.abs(targetHoverX - root.rotation.x) > 0.001 ||
          Math.abs(targetHoverY - root.rotation.y) > 0.001)
      ) {
        return true;
      }
      return performance.now() < activeUntilMs;
    },
    render: (_renderer, _nowMs, dtSec) => {
      if (disposed) return;
      const dt = Math.min(dtSec, 0.05);

      if (cameraGoal) {
        camera.position.lerp(cameraGoal.pos, Math.min(1, dt * 7));
        controls.target.lerp(cameraGoal.target, Math.min(1, dt * 7));
        if (
          camera.position.distanceTo(cameraGoal.pos) < 0.02 &&
          controls.target.distanceTo(cameraGoal.target) < 0.02
        ) {
          cameraGoal = null;
        }
      }

      if (autoRotate) {
        root.rotation.y += dt * 0.48;
      } else if (options.hoverTilt) {
        const follow = Math.min(1, dt * 8);
        root.rotation.x += (targetHoverX - root.rotation.x) * follow;
        root.rotation.y += (targetHoverY - root.rotation.y) * follow;
      }

      controls.update();
      camera.updateMatrixWorld();
      root.updateMatrixWorld();

      dynUniforms.uTime.value = (performance.now() - mountStartMs) * 0.001;

      // Transform fixed world studio lights + card local tangent axes into current camera view space every frame!
      worldToViewMat.setFromMatrix4(camera.matrixWorldInverse);
      dynUniforms.uViewL1.value
        .copy(tmpL1.copy(worldLightPos1).normalize())
        .applyMatrix3(worldToViewMat)
        .normalize();
      dynUniforms.uViewL2.value
        .copy(tmpL2.copy(worldLightPos2).normalize())
        .applyMatrix3(worldToViewMat)
        .normalize();
      dynUniforms.uViewL3.value
        .copy(tmpL3.copy(worldLightPos3).normalize())
        .applyMatrix3(worldToViewMat)
        .normalize();

      cardWorldMat.setFromMatrix4(root.matrixWorld);
      dynUniforms.uViewT.value
        .copy(tmpT.set(1, 0, 0).applyMatrix3(cardWorldMat))
        .applyMatrix3(worldToViewMat)
        .normalize();
      dynUniforms.uViewB.value
        .copy(tmpB.set(0, 1, 0).applyMatrix3(cardWorldMat))
        .applyMatrix3(worldToViewMat)
        .normalize();

      const dpr = options.tileFraming
        ? Math.min(window.devicePixelRatio || 1, 2)
        : sharedWebGLStudio.previewDpr(orbitDragging);
      const ok = sharedWebGLStudio.renderAndBlit(
        scene,
        camera,
        displayCanvas,
        curWidth,
        curHeight,
        dpr,
        1.14,
      );
      if (ok) {
        displayCanvas.dataset.blitted = "1";
      }
    },
  });

  const onResize = (): void => {
    if (disposed) return;
    curWidth = Math.max(120, container.clientWidth || options.width || 320);
    curHeight = Math.max(120, container.clientHeight || height);
    camera.aspect = curWidth / curHeight;
    camera.updateProjectionMatrix();
    if (!userInteracted) {
      const nextPose = resolvePresetPose(activePreset, camera.aspect);
      camera.position.copy(nextPose.pos);
      controls.target.copy(nextPose.target);
      controls.update();
    }
    bumpActive(250);
  };
  const ro = options.tileFraming ? null : new ResizeObserver(onResize);
  ro?.observe(container);

  return {
    setCameraPreset(preset: Sleeve3DCameraPreset) {
      if (preset === activePreset && !userInteracted) return;
      activePreset = preset;
      cameraGoal = resolvePresetPose(preset, camera.aspect);
      bumpActive(600);
    },
    setAutoRotate(enabled: boolean) {
      autoRotate = enabled;
      bumpActive(300);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      if (!options.tileFraming) sharedWebGLStudio.setInteracting(liveId, false);
      unregisterLive();
      ro?.disconnect();
      controls.removeEventListener("start", onControlsStart);
      controls.removeEventListener("end", onControlsEnd);
      controls.removeEventListener("change", onControlsChange);
      displayCanvas.removeEventListener("pointermove", onCanvasInteract);
      displayCanvas.removeEventListener("pointerdown", onCanvasInteract);
      displayCanvas.removeEventListener("wheel", onCanvasInteract);
      if (options.hoverTilt) {
        displayCanvas.removeEventListener("pointerdown", onPointerDown);
        window.removeEventListener("pointerup", onPointerUp);
        displayCanvas.removeEventListener("pointermove", onPointerMove);
        displayCanvas.removeEventListener("pointerleave", onPointerLeave);
      }
      controls.removeEventListener("start", stopTween);
      controls.dispose();
      for (const t of disposableTextures) t.dispose();
      for (const g of disposableGeometries) g.dispose();
      for (const m of disposableMaterials) m.dispose();
      displayCanvas.remove();
    },
  };
}

const SLEEVE_TILE_3D_CACHE = new Map<string, string>();
type SleeveTileInflightEntry = {
  promise: Promise<string | null>;
  activeCallers: number;
  abortAll: () => void;
};
const SLEEVE_TILE_3D_INFLIGHT = new Map<string, SleeveTileInflightEntry>();
let sleeveTileQueue: Promise<void> = Promise.resolve();

/**
 * Render an exact 3D studio still of any sleeve or card back using the exact
 * same `mountCosmeticSleeve3D` PBR scene, shaders, and lighting as the hero
 * preview, serialized through `sharedWebGLStudio` so grid tiles match 1:1.
 */
export function renderCosmeticSleeveTile3D(
  spec: CosmeticSleeve3DSpec,
  options: {
    cardFaceUrl: string;
    magicBackUrl: string;
    cardBackStyle: CardBack3DStyle;
    width?: number;
    height?: number;
    signal?: AbortSignal;
  },
): Promise<string | null> {
  if (options.signal?.aborted) return Promise.resolve(null);
  const width = options.width ?? 160;
  const height = options.height ?? 224;
  const cardBackStyle: CardBack3DStyle =
    spec.defaultBackStyle ?? options.cardBackStyle;
  const key = `${spec.id}:${cardBackStyle}:${options.magicBackUrl}:${width}x${height}`;
  const cached = SLEEVE_TILE_3D_CACHE.get(key);
  if (cached) return Promise.resolve(cached);

  let entry = SLEEVE_TILE_3D_INFLIGHT.get(key);
  if (!entry) {
    let abortAllFn = (): void => {};
    let abortedAll = false;

    const promise = new Promise<string | null>((resolve) => {
      sleeveTileQueue = sleeveTileQueue.then(
        async () => {
          await sharedWebGLStudio.waitUntilNotInteracting();
          await new Promise<void>((done) => {
            if (
              abortedAll ||
              typeof document === "undefined" ||
              !sharedWebGLStudio.getRenderer()
            ) {
              resolve(null);
              done();
              return;
            }
            const host = document.createElement("div");
            host.style.width = `${width}px`;
            host.style.height = `${height}px`;
            let finished = false;
            let handle: CosmeticSleeve3DHandle | null = null;
            let timeoutId: number | null = null;

            const abortEarly = (): void => {
              abortedAll = true;
              if (finished) return;
              finished = true;
              if (timeoutId !== null) window.clearTimeout(timeoutId);
              handle?.dispose();
              resolve(null);
              done();
            };
            abortAllFn = abortEarly;

            const capture = (): void => {
              if (finished) return;
              finished = true;
              if (timeoutId !== null) window.clearTimeout(timeoutId);
              const runCapture = (): void => {
                if (abortedAll) {
                  handle?.dispose();
                  resolve(null);
                  done();
                  return;
                }
                sharedWebGLStudio.wake();
                window.requestAnimationFrame(() => {
                  window.requestAnimationFrame(() => {
                    let dataUrl: string | null = null;
                    try {
                      const canvas = host.querySelector("canvas");
                      if (
                        canvas &&
                        canvas.dataset.blitted === "1" &&
                        canvas.width > 0 &&
                        canvas.height > 0
                      ) {
                        const webp = canvas.toDataURL("image/webp", 0.9);
                        dataUrl = webp.startsWith("data:image/webp")
                          ? webp
                          : canvas.toDataURL("image/png");
                        SLEEVE_TILE_3D_CACHE.set(key, dataUrl);
                      }
                    } catch {
                      dataUrl = null;
                    }
                    handle?.dispose();
                    resolve(dataUrl);
                    done();
                  });
                });
              };
              if (sharedWebGLStudio.isInteracting()) {
                void sharedWebGLStudio.waitUntilNotInteracting().then(runCapture);
              } else {
                runCapture();
              }
            };

            handle = mountCosmeticSleeve3D({
              container: host,
              spec,
              cardFaceUrl: options.cardFaceUrl,
              cardBackStyle,
              magicBackUrl: options.magicBackUrl,
              cameraPreset: "back",
              autoRotate: false,
              showPedestal: false,
              hoverTilt: false,
              tileFraming: true,
              width,
              height,
              onTexturesLoaded: capture,
            });
            timeoutId = window.setTimeout(abortEarly, 15000);
          });
        },
      );
    }).finally(() => {
      SLEEVE_TILE_3D_INFLIGHT.delete(key);
    });

    entry = {
      promise,
      activeCallers: 0,
      abortAll: () => {
        abortedAll = true;
        abortAllFn();
      },
    };
    SLEEVE_TILE_3D_INFLIGHT.set(key, entry);
  }

  const sharedEntry = entry;
  sharedEntry.activeCallers += 1;
  const callerSignal = options.signal;
  if (!callerSignal) {
    return sharedEntry.promise;
  }

  return new Promise<string | null>((resolve) => {
    let settled = false;
    const onCallerAbort = (): void => {
      if (settled) return;
      settled = true;
      sharedEntry.activeCallers = Math.max(0, sharedEntry.activeCallers - 1);
      if (sharedEntry.activeCallers === 0) {
        sharedEntry.abortAll();
      }
      resolve(null);
    };
    if (callerSignal.aborted) {
      onCallerAbort();
      return;
    }
    callerSignal.addEventListener("abort", onCallerAbort, { once: true });
    void sharedEntry.promise.then((result) => {
      if (settled) return;
      settled = true;
      callerSignal.removeEventListener("abort", onCallerAbort);
      resolve(result);
    });
  });
}
