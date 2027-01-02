import {
  applySleeveFilm,
  studioSleeveFilm,
  type SleeveFilm,
  type SleeveFilmKind,
} from "spellwake-renderer-benchmark/sleeve-film";
import {
  createSleeveWearProfile,
  type SleeveWearProfile,
  type SleeveWearTierSpec,
} from "spellwake-renderer-benchmark/wear-effects";
import { isCardBackPrint, printPaths, type CardBackPrint } from "./card-back-prints";
import {
  holderMaterial,
  sleeveAssetBase,
  specialtyFinish,
  specialtyMaterial,
} from "./specialty-sleeve";
import { applyPremiumPrint } from "./premium-material";
import { premiumPrintPaths } from "./premium-prints";
import { midnightPrintPaths, type MidnightSurface } from "./midnight-prints";
import * as THREE from "three";
import {
  cleanCardCornerWedges,
  cleanThreeTextureCorners,
} from "@spellwake/stage-3d";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import {
  heroWebGLStage,
  renderModel3DStillBitmap,
  sharedWebGLStudio,
  type HeroWebGLClaim,
} from "@spellwake/stage-3d";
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
  patreonPrintPaths,
  isPatreonTierSlug,
  type PatreonSleeveMaterialConfig,
  type PatreonTierSlug,
} from "./patreon-prints";

export {
  PATREON_SLEEVE_CONFIGS,
  isPatreonTierSlug,
  type PatreonSleeveMaterialConfig,
  type PatreonTierSlug,
};

function ensureUv2(geo: THREE.BufferGeometry): void {
  if (geo.attributes.uv2 || !geo.attributes.uv) return;
  const uv = geo.attributes.uv as THREE.BufferAttribute;
  geo.setAttribute("uv2", new THREE.BufferAttribute(uv.array.slice(0), 2));
}

export type PremiumSleeveSlug =
  // Set A: 6 upgraded existing specialty store sleeves & flagship card back
  | "ruby_mirror_gloss"
  | "emerald_dual_matte"
  | "gunmetal_brass"
  | "prismatic_holo"
  | "gilded_foil_obsidian"
  | "spellwake_gilded_flagship"
  // Collector sleeves
  | "celestial_astrolabe"
  | "blood_ruby_lacquer"
  | "obsidian_kintsugi"
  | "prism_mosaic"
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
  // Collector sleeves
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
  prism_mosaic: {
    coat: 0.92,
    coatRough: 0.03,
    normalScale: 1.35,
    sheen: 0.0,
    sheenColor: 0x000000,
    fxMode: 3,
    stockHex: 0x121520,
    isMatte: false,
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
  | "patreon-print"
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

/** Only the opaque polymer sleeves share these sheets. Clear holders, prints,
 * specialty panels and collectors have their own materials. */
export function sleeveFilmKind(spec: CosmeticSleeve3DSpec | null): SleeveFilmKind | null {
  switch (spec?.finishKind) {
    case "solid-color-matte":
    case "charcoal-default-matte":
    case "midnight-default-matte":
      return "matte";
    case "solid-color-gloss":
    case "charcoal-default-gloss":
    case "midnight-default-gloss":
      return "gloss";
    case "patreon-print":
      return spec.patreonTier
        ? PATREON_SLEEVE_CONFIGS[spec.patreonTier].isMatte ? "matte" : "gloss"
        : null;
    default:
      return null;
  }
}

export function sleevePigment(spec: CosmeticSleeve3DSpec): number {
  if (spec.finishKind === "charcoal-default-matte") return 0x11141a;
  if (spec.finishKind === "charcoal-default-gloss") return 0x1b1e26;
  if (spec.solidHex === undefined) throw new Error("Missing sleeve pigment for " + spec.id);
  return spec.solidHex;
}

function bindEngravedPrint(
  material: THREE.MeshPhysicalMaterial,
  paths: { ink: string; relief: string; leaf: string },
  load: (url: string) => THREE.Texture,
): void {
  const ink = load(sleeveAssetBase + paths.ink);
  const normal = load(sleeveAssetBase + paths.relief);
  const leaf = load(sleeveAssetBase + paths.leaf);
  ink.colorSpace = THREE.SRGBColorSpace;
  material.color.setHex(0xffffff);
  material.map = ink;
  material.normalMap = normal;
  // Green holds roughness and blue holds metal coverage.
  material.roughnessMap = material.metalnessMap = leaf;
}

function addFilmGrain(
  material: THREE.MeshPhysicalMaterial,
  stock: THREE.Texture,
  stockScale: number,
  grainMask: number,
): void {
  // Add the shared film grain in tangent space. Keep the normal chunk
  // available for the deck's optional wear pass.
  const prevKey = material.customProgramCacheKey;
  material.customProgramCacheKey = () => `${prevKey.call(material)}:film-grain`;
  const optics = material.onBeforeCompile;
  material.onBeforeCompile = (shader, renderer) => {
    optics.call(material, shader, renderer);
    shader.uniforms.stockTexture = { value: stock };
    shader.uniforms.stockScale = { value: stockScale };
    shader.uniforms.grainMask = { value: grainMask };
    shader.fragmentShader =
      "uniform sampler2D stockTexture;\nuniform float stockScale; uniform float grainMask;\n" +
      shader.fragmentShader.replace(
        "#include <normal_fragment_maps>",
        `#include <normal_fragment_maps>
        vec2 grain = texture2D(stockTexture, vNormalMapUv).xy * 2.0 - 1.0;
        grain *= stockScale * (1.0 - grainMask * metalnessFactor);
        normal = normalize(normal * length(mapN) + tbn * vec3(grain, 0.0));`,
      );
  };
}

export function applyMidnightPrint(
  material: THREE.MeshPhysicalMaterial,
  surface: MidnightSurface,
  load: (url: string) => THREE.Texture,
): void {
  const matte = surface === "matte";
  const sleeve = surface !== "back";
  if (sleeve && material.normalMap) {
    addFilmGrain(material, material.normalMap, material.normalScale.x * (matte ? 1.21 : 1), 0.93);
  }
  bindEngravedPrint(material, midnightPrintPaths(surface), load);
  if (!sleeve) material.aoMap = material.metalnessMap;
  material.normalScale.setScalar(0.94);
  material.metalness = 0.89;
  material.roughness = 1;
  material.specularIntensity = matte ? 0.66 : sleeve ? 0.18 : 0.37;
  material.clearcoat = matte ? 0.02 : sleeve ? 0.14 : 0.055;
  material.clearcoatRoughness = matte ? 0.65 : sleeve ? 0.77 : 0.48;
  material.envMapIntensity = 1.18;
  material.needsUpdate = true;
}

/** Apply the same engraved print in the picker and on the table.
 * Opaque sleeves already carry film normals. Bare cards use only the paper relief. */
export function applyPatreonPrint(
  material: THREE.MeshPhysicalMaterial,
  tier: PatreonTierSlug,
  surface: "sleeve" | "back",
  load: (url: string) => THREE.Texture,
  light: Pick<DynamicFoilUniforms, "uTime">,
): void {
  const cfg = PATREON_SLEEVE_CONFIGS[tier];
  const sleeve = surface === "sleeve";
  const glass = sleeve && !cfg.isMatte;
  const stock = sleeve ? material.normalMap : null;
  const stockScale = material.normalScale.x;
  const paths = patreonPrintPaths(tier, surface);
  bindEngravedPrint(material, paths, load);
  material.normalScale.setScalar(0.88);
  material.metalness = 0.91;
  material.roughness = glass ? 1.22 : 0.94;
  material.iridescence = 0;
  material.specularIntensity = sleeve ? 0.32 : 0.24;
  material.clearcoat = glass ? 0.16 : sleeve ? 0.052 : 0.03;
  material.clearcoatRoughness = glass ? 0.63 : 0.42;
  material.sheen = cfg.sheen * (sleeve ? 0.64 : 0.32);
  material.sheenRoughness = 0.45;
  material.sheenColor.setHex(cfg.sheenColor);
  material.envMapIntensity = sleeve ? 1.2 : 1.25;
  patchPremiumSleeveOpticalShader(material, tier + "-" + surface, cfg.fxMode, light);
  if (stock) addFilmGrain(material, stock, stockScale, 0.90);
  material.needsUpdate = true;
}

/** Shared by the shop, the viewer and every seat at the table, before wear. */
export function applyOpaqueSleeve(
  material: THREE.MeshPhysicalMaterial,
  spec: CosmeticSleeve3DSpec,
  film: SleeveFilm,
  light: Pick<DynamicFoilUniforms, "uTime">,
  loadPrint: (url: string) => THREE.Texture,
): void {
  applySleeveFilm(material, film);
  material.color.setHex(0xffffff);
  if (spec.finishKind === "patreon-print" && spec.patreonTier) {
    applyPatreonPrint(material, spec.patreonTier, "sleeve", loadPrint, light);
  } else if (spec.finishKind.startsWith("midnight-default-")) {
    applyMidnightPrint(material, film.kind, loadPrint);
  } else {
    material.color.setHex(sleevePigment(spec));
    material.metalness = spec.finishKind === "charcoal-default-matte" ? 0.04 : 0.03;
  }
}

function sleeveStill(
  spec: CosmeticSleeve3DSpec,
  kind: SleeveFilmKind,
  width: number,
  height: number,
) {
  // Concealed cards in a pile only need the reverse. Never request a card face.
  return renderModel3DStillBitmap(async () => {
    const { film, ready } = studioSleeveFilm(kind);
    await ready;
    const textures: THREE.Texture[] = [];
    const material = new THREE.MeshPhysicalMaterial();
    const pending: Promise<void>[] = [];
    const loader = new THREE.TextureLoader();
    applyOpaqueSleeve(material, spec, film, { uTime: { value: 0 } }, (url) => {
      let texture!: THREE.Texture;
      pending.push(new Promise<void>((resolve, reject) => {
        texture = loader.load(url, () => resolve(), undefined, reject);
      }));
      textures.push(texture);
      return texture;
    });
    try {
      await Promise.all(pending);
    } catch (error) {
      material.dispose();
      for (const texture of textures) texture.dispose();
      throw error;
    }
    const geometry = new THREE.PlaneGeometry(width / height, 1);
    return {
      object: new THREE.Mesh(geometry, material),
      configureCamera(camera) {
        camera.position.z = 0.5 / Math.tan(THREE.MathUtils.degToRad(camera.fov / 2));
      },
      dispose() {
        geometry.dispose();
        material.dispose();
        for (const texture of textures) texture.dispose();
      },
    };
  }, { width, height, lighting: "foil", cacheKey: "sleeve-reverse:" + spec.id + ":" + width + "x" + height });
}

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
  /** Internal: skip registering in the RAF live loop; caller invokes `captureBitmap()` directly inside `enqueueStill`. */
  directTileCapture?: boolean;
};

export type CosmeticSleeve3DHandle = {
  setCameraPreset(preset: Sleeve3DCameraPreset): void;
  setAutoRotate(enabled: boolean): void;
  captureBitmap?: () => Promise<ImageBitmap | null>;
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

/**
 * The inside of a worn sleeve's opaque back panel, as seen around the card from
 * the front. The printed back hides while a card lies face up, and without this
 * the border would show bare table instead of sleeve.
 */
export function createWornSleeveLining(back: THREE.BufferGeometry): THREE.BufferGeometry {
  const lining = back.clone();
  const index = Array.from(back.getIndex()!.array);
  for (let i = 0; i < index.length; i += 3) {
    [index[i + 1], index[i + 2]] = [index[i + 2]!, index[i + 1]!];
  }
  lining.setIndex(index);
  lining.computeVertexNormals();
  return lining;
}

/** Outline of a worn sleeve, stretched slightly past a fresh one. */
export const WORN_SLEEVE_WIDTH = SLEEVE_WIDTH + 0.06;
export const WORN_SLEEVE_HEIGHT = SLEEVE_HEIGHT + 0.09;

/** The strongest bend that neither peels the side seam nor tears a corner off. */
const TABLE_SLEEVE_BEND = 0.78;

/**
 * Worn sleeves keep their whole outline on the table. A torn or folded corner
 * reads as a clipped card at hand size, so wear shows in the film's creases,
 * scratches and grime, with only a slight curl at each tip.
 */
export function tableSleeveWear(
  tier: SleeveWearTierSpec,
  seed: number,
): { spec: SleeveWearTierSpec; profile: SleeveWearProfile } {
  const profile = createSleeveWearProfile(seed);
  return {
    spec: { ...tier, cornerBend: Math.min(tier.cornerBend, TABLE_SLEEVE_BEND) },
    profile: {
      ...profile,
      corners: profile.corners.map((corner) => ({ ...corner, maxFoldRad: corner.maxFoldRad * 0.25 })),
    },
  };
}

/** Outer dimensions of the rigid holder before table scaling. */
export const TOPLOADER_WIDTH = 2.82;
export const TOPLOADER_HEIGHT = 3.84;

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
  const outerW = TOPLOADER_WIDTH;
  const outerH = TOPLOADER_HEIGHT;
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

function hexToCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

export type PaintCosmeticSleeve2DOptions = {
  /** Omit simulated highlights when supplying pigment to a lit 3D preview. */
  albedoOnly?: boolean;
  magicBackUrl?: string | undefined;
  /** Draw 2D card clip & outer hairline border (default true for 2D UI tiles; set false for 3D UV texture maps). */
  drawBorder?: boolean | undefined;
  onReady?: (() => void) | undefined;
};

/**
 * Paint an unlit print for a 3D material, or a finished reverse for a concealed slot.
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
  const printMaps = premiumPrintPaths(spec.premiumSlug);
  if (pressed || printMaps || fk === "clear-rigid-toploader") {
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
    img.src = pressed?.flat ?? sleeveAssetBase + (printMaps?.ink ?? "cosmetics/sleeves/clear.webp");
    return () => {
      cancelled = true;
    };
  }
  let print: string | undefined;
  if (fk === "bare-card") {
    const style = spec.defaultBackStyle;
    if (style === "spellwake-midnight-default") print = midnightPrintPaths("back").ink;
    else if (isPatreonTierSlug(style)) print = patreonPrintPaths(style, "back").ink;
    else if (isCardBackPrint(style)) print = printPaths(style).color;
  } else if (options?.albedoOnly) {
    if (fk === "patreon-print" && spec.patreonTier) {
      print = patreonPrintPaths(spec.patreonTier, "sleeve").ink;
    } else if (fk === "midnight-default-matte" || fk === "midnight-default-gloss") {
      print = midnightPrintPaths(fk === "midnight-default-matte" ? "matte" : "gloss").ink;
    }
  }
  if (print) {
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
      if (!cancelled) console.error("Unable to load print", spec.id, img.src);
    };
    img.src = sleeveAssetBase + print;
    return () => { cancelled = true; };
  }
  const film = sleeveFilmKind(spec);
  if (film) {
    if (!options?.albedoOnly) {
      ctx.restore();
      void sleeveStill(spec, film, width, height).then((image) => {
        if (cancelled) return;
        if (!image) {
          console.error("Could not render sleeve reverse", spec.id);
          return;
        }
        ctx.save();
        clipCard();
        ctx.drawImage(image, 0, 0, width, height);
        ctx.restore();
        options?.onReady?.();
      });
    } else {
      ctx.fillStyle = hexToCss(sleevePigment(spec));
      ctx.fillRect(0, 0, width, height);
      ctx.restore();
      options.onReady?.();
    }
    return () => { cancelled = true; };
  }

  if (fk === "bare-card") {
    const backStyle = spec.defaultBackStyle;
    if (!backStyle) throw new Error("Missing card back style for " + spec.id);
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
  const maps = premiumPrintPaths(slug);
  if (maps) {
    applyPremiumPrint(mat, maps, loader, trackTex);
    return;
  }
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

type CachedSleeveTextureEntry = {
  texture: THREE.Texture;
  loaded: boolean;
  failed: boolean;
  waiters: Array<(tex: THREE.Texture | null) => void>;
};

const MAX_SLEEVE_TEXTURE_CACHE = 256;
const STUDIO_SLEEVE_TEXTURE_CACHE = new Map<string, CachedSleeveTextureEntry>();
const HERO_SLEEVE_TEXTURE_CACHE = new Map<string, CachedSleeveTextureEntry>();
let sleeveTextureRestoreBound = false;

function ensureSleeveTextureRestoreHook(): void {
  if (sleeveTextureRestoreBound) return;
  sleeveTextureRestoreBound = true;
  sharedWebGLStudio.onContextRestored(() => {
    for (const entry of STUDIO_SLEEVE_TEXTURE_CACHE.values()) {
      entry.texture.dispose();
    }
    STUDIO_SLEEVE_TEXTURE_CACHE.clear();
  });
  heroWebGLStage.onContextRestored(() => {
    for (const entry of HERO_SLEEVE_TEXTURE_CACHE.values()) {
      entry.texture.dispose();
    }
    HERO_SLEEVE_TEXTURE_CACHE.clear();
  });
}

function evictSleeveTextureCacheIfNeeded(
  cache: Map<string, CachedSleeveTextureEntry>,
): void {
  while (cache.size >= MAX_SLEEVE_TEXTURE_CACHE) {
    const oldestKey = cache.keys().next().value;
    if (oldestKey === undefined) break;
    const oldest = cache.get(oldestKey);
    cache.delete(oldestKey);
    if (oldest?.loaded) oldest.texture.dispose();
  }
}

type SharedSleeveGeometries = {
  filmFaceGeo: THREE.BufferGeometry;
  filmStockGeo: THREE.BufferGeometry;
  pinchedSeamGeo: THREE.BufferGeometry;
  backZ: number;
  frontZ: number;
};
let cachedTileSleeveGeos: SharedSleeveGeometries | null = null;
function getSharedTileSleeveGeometries(): SharedSleeveGeometries {
  if (cachedTileSleeveGeos) return cachedTileSleeveGeos;
  const sleeveShape = createCardSilhouette(
    SLEEVE_WIDTH,
    SLEEVE_HEIGHT,
    SLEEVE_CORNER_RADIUS,
  );
  const contour = sleeveShape.getPoints(24);
  const panelScaleX = 2.52 / SLEEVE_WIDTH;
  const panelScaleY = (3.55 + SLEEVE_HEIGHT) / 2 / SLEEVE_HEIGHT;
  const panelOffsetY = (SLEEVE_HEIGHT - 3.55) / 4;
  const backZ = -0.017;
  const frontZ = 0.015;

  const filmFaceGeo = createMappedFaceGeometry(
    sleeveShape,
    SLEEVE_WIDTH,
    SLEEVE_HEIGHT,
    14,
  );
  ensureUv2(filmFaceGeo);
  filmFaceGeo.scale(panelScaleX, panelScaleY, 1);
  filmFaceGeo.translate(0, panelOffsetY, 0);

  const filmStockGeo = new THREE.ExtrudeGeometry(sleeveShape, {
    depth: 0.005,
    bevelEnabled: false,
    curveSegments: 10,
    steps: 1,
  });
  filmStockGeo.translate(0, 0, -0.0155);
  filmStockGeo.scale(panelScaleX * 0.996, panelScaleY * 0.996, 1);
  filmStockGeo.translate(0, panelOffsetY, 0);

  const pinchedSeamGeo = createPressedSleeveSeam(contour, {
    panelScaleX,
    panelScaleY,
    panelOffsetY,
    backZ,
    frontZ,
    sealThickness: 0.0018,
    openingY: SLEEVE_HEIGHT / 2 - 0.0001,
  });

  cachedTileSleeveGeos = {
    filmFaceGeo,
    filmStockGeo,
    pinchedSeamGeo,
    backZ,
    frontZ,
  };
  return cachedTileSleeveGeos;
}

function createCachedSleeveTextureLoader(
  loadingManager: THREE.LoadingManager,
  onStartLoad: () => void,
  useHeroCache = false,
): {
  loader: THREE.TextureLoader;
  loadCleaned: (
    url: string,
    onReady: (tex: THREE.Texture) => void,
  ) => void;
} {
  ensureSleeveTextureRestoreHook();
  const cache = useHeroCache
    ? HERO_SLEEVE_TEXTURE_CACHE
    : STUDIO_SLEEVE_TEXTURE_CACHE;
  const baseLoader = new THREE.TextureLoader();
  baseLoader.setCrossOrigin("anonymous");

  const loadSyncCached: THREE.TextureLoader["load"] = (
    url,
    onLoad,
    _onProgress,
    onError,
  ) => {
    const cacheKey = `raw:${url}`;
    const existing = cache.get(cacheKey);
    if (existing && !existing.failed) {
      cache.delete(cacheKey);
      cache.set(cacheKey, existing);
      const cachedTex = existing.texture as THREE.Texture<HTMLImageElement>;
      if (existing.loaded) {
        onLoad?.(cachedTex);
      } else {
        onStartLoad();
        const itemKey = `${cacheKey}#${Math.random().toString(36).slice(2)}`;
        loadingManager.itemStart(itemKey);
        existing.waiters.push((tex) => {
          if (tex) {
            onLoad?.(tex as THREE.Texture<HTMLImageElement>);
          } else {
            loadingManager.itemError(url);
            onError?.(new Error(`Unable to load ${url}`));
          }
          loadingManager.itemEnd(itemKey);
        });
      }
      return cachedTex;
    }

    onStartLoad();
    evictSleeveTextureCacheIfNeeded(cache);
    const itemKey = `${cacheKey}#${Math.random().toString(36).slice(2)}`;
    loadingManager.itemStart(itemKey);
    const entry: CachedSleeveTextureEntry = {
      texture: null as unknown as THREE.Texture,
      loaded: false,
      failed: false,
      waiters: [],
    };
    const tex = baseLoader.load(
      url,
      (loadedTex) => {
        entry.loaded = true;
        const waiters = entry.waiters.splice(0);
        onLoad?.(loadedTex);
        loadingManager.itemEnd(itemKey);
        for (const w of waiters) w(loadedTex);
      },
      undefined,
      (err) => {
        entry.failed = true;
        cache.delete(cacheKey);
        const waiters = entry.waiters.splice(0);
        loadingManager.itemError(url);
        loadingManager.itemEnd(itemKey);
        onError?.(err);
        for (const w of waiters) w(null);
      },
    );
    entry.texture = tex;
    cache.set(cacheKey, entry);
    return tex;
  };

  // Subclass-compatible TextureLoader wrapper so helpers calling `loader.load(...)`
  // transparently share GPU-resident textures across hero switches and tile stills.
  const cachedLoader = new THREE.TextureLoader(loadingManager);
  cachedLoader.setCrossOrigin("anonymous");
  cachedLoader.load = loadSyncCached;

  const loadCleaned = (
    url: string,
    onReady: (tex: THREE.Texture) => void,
  ): void => {
    const cacheKey = `cleaned:${url}`;
    const existing = cache.get(cacheKey);
    if (existing && !existing.failed) {
      cache.delete(cacheKey);
      cache.set(cacheKey, existing);
      if (existing.loaded) {
        onReady(existing.texture);
      } else {
        onStartLoad();
        const itemKey = `${cacheKey}#${Math.random().toString(36).slice(2)}`;
        loadingManager.itemStart(itemKey);
        existing.waiters.push((tex) => {
          if (tex) onReady(tex);
          else loadingManager.itemError(url);
          loadingManager.itemEnd(itemKey);
        });
      }
      return;
    }

    onStartLoad();
    evictSleeveTextureCacheIfNeeded(cache);
    const itemKey = `${cacheKey}#${Math.random().toString(36).slice(2)}`;
    loadingManager.itemStart(itemKey);
    const entry: CachedSleeveTextureEntry = {
      texture: null as unknown as THREE.Texture,
      loaded: false,
      failed: false,
      waiters: [],
    };
    cache.set(cacheKey, entry);
    baseLoader.load(
      url,
      (rawTex) => {
        const cleaned = cleanThreeTextureCorners(rawTex);
        cleaned.colorSpace = THREE.SRGBColorSpace;
        cleaned.anisotropy = 8;
        entry.texture = cleaned;
        entry.loaded = true;
        const waiters = entry.waiters.splice(0);
        onReady(cleaned);
        loadingManager.itemEnd(itemKey);
        for (const w of waiters) w(cleaned);
      },
      undefined,
      () => {
        entry.failed = true;
        cache.delete(cacheKey);
        const waiters = entry.waiters.splice(0);
        loadingManager.itemError(url);
        loadingManager.itemEnd(itemKey);
        for (const w of waiters) w(null);
      },
    );
  };

  return { loader: cachedLoader, loadCleaned };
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
      // Frame the sleeve cleanly inside the chamber at 100% canvas height
      // (avoiding oversized 146% CSS overhang and extra GPU->2D blit pixels).
      pose.pos.multiplyScalar(0.95);
      pose.target.y -= 0.14;
      pose.pos.y -= 0.06;
    }
    return pose;
  };

  let curWidth = Math.max(120, options.width || container.clientWidth || 320);
  let curHeight = Math.max(120, container.clientHeight || height);
  // Hero previews render directly onto the dedicated onscreen WebGL2 stage
  // (eliminating the per-frame `ctx2d.drawImage(webglCanvas)` stall on Windows).
  const heroClaim: HeroWebGLClaim | null = options.tileFraming
    ? null
    : heroWebGLStage.claim(container);
  if (!heroClaim && !sharedWebGLStudio.getRenderer()) {
    console.error("WebGL is unavailable for sleeve preview", spec.id);
    return { setCameraPreset() {}, setAutoRotate() {}, dispose() {} };
  }
  const displayCanvas = heroClaim
    ? heroClaim.canvas
    : document.createElement("canvas");
  if (!heroClaim) {
    displayCanvas.style.display = "block";
    displayCanvas.style.width = "100%";
    displayCanvas.style.height = "100%";
    displayCanvas.style.touchAction = "none";
    container.replaceChildren(displayCanvas);
  }

  const scene = new THREE.Scene();
  const sharedEnv = heroClaim
    ? heroClaim.getEnvironment("foil")
    : sharedWebGLStudio.getEnvironment("foil");
  if (sharedEnv) scene.environment = sharedEnv;
  scene.environmentIntensity = 1.35;

  const initialPose = resolvePresetPose(
    options.cameraPreset,
    curWidth / curHeight,
  );
  const camera = new THREE.PerspectiveCamera(34, curWidth / curHeight, 0.1, 40);
  camera.position.copy(initialPose.pos);

  const controls = options.tileFraming
    ? null
    : new OrbitControls(camera, displayCanvas);
  if (controls) {
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;
    controls.minDistance = 2.4;
    controls.maxDistance = 18.0;
    controls.target.copy(initialPose.target);
    controls.update();
  } else {
    camera.lookAt(initialPose.target);
  }

  const stopTween = (): void => {
    userInteracted = true;
    cameraGoal = null;
  };
  controls?.addEventListener("start", stopTween);

  scene.add(new THREE.HemisphereLight(0xf6eedf, 0x0d121c, 0.68));
  const worldLightPos1 = new THREE.Vector3(-3.2, 4.4, -4.6);
  const worldLightPos2 = new THREE.Vector3(3.4, 3.0, 4.5);
  const worldLightPos3 = new THREE.Vector3(2.8, 3.8, -3.4);

  const keyLight = new THREE.DirectionalLight(0xfff1d6, 2.5);
  keyLight.position.copy(worldLightPos1);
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

  const disposableGeometries: THREE.BufferGeometry[] = [];
  const disposableMaterials: THREE.Material[] = [];

  // Shared GPU textures are owned by `SLEEVE_TEXTURE_CACHE` and disposed on
  // context restore/eviction, so per-mount teardown never forces re-uploads.
  const trackTex = <T extends THREE.Texture>(t: T): T => t;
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
    scene.add(plinth);
  }

  const root = new THREE.Group();
  scene.add(root);

  let targetHoverX = 0;
  let targetHoverY = 0;
  let isDragging = false;
  let cachedRect: DOMRect | null = null;
  const refreshRect = (): DOMRect => {
    cachedRect = displayCanvas.getBoundingClientRect();
    return cachedRect;
  };
  const onPointerDown = (): void => {
    isDragging = true;
    targetHoverX = 0;
    targetHoverY = 0;
  };
  const onPointerUp = (): void => {
    isDragging = false;
  };
  const onPointerEnter = (): void => {
    refreshRect();
  };
  const onPointerMove = (event: PointerEvent): void => {
    if (!options.hoverTilt || isDragging || userInteracted) return;
    const rect = cachedRect ?? refreshRect();
    const nx = (event.clientX - rect.left) / Math.max(1, rect.width) - 0.5;
    const ny = (event.clientY - rect.top) / Math.max(1, rect.height) - 0.5;
    // Camera faces the back (-Z) when cameraPreset === "back", so invert X sign for intuitive follow.
    targetHoverY = -nx * 0.42;
    targetHoverX = -ny * 0.28;
  };
  let activeUntilMs = performance.now() + 900;
  let orbitDragging = false;
  let interactionCooldownId: number | null = null;
  let wakeHeroLoop = (): void => {};
  const bumpActive = (ms = 650): void => {
    activeUntilMs = Math.max(activeUntilMs, performance.now() + ms);
    if (heroClaim) {
      wakeHeroLoop();
    } else {
      sharedWebGLStudio.wake();
    }
  };

  const onPointerLeave = (): void => {
    targetHoverX = 0;
    targetHoverY = 0;
    isDragging = false;
    bumpActive(650);
  };
  if (options.hoverTilt && !options.tileFraming) {
    displayCanvas.addEventListener("pointerenter", onPointerEnter);
    displayCanvas.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("pointerup", onPointerUp);
    displayCanvas.addEventListener("pointermove", onPointerMove);
    displayCanvas.addEventListener("pointerleave", onPointerLeave);
  }

  const loadingManager = new THREE.LoadingManager();
  let startedLoads = 0;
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
  const { loader, loadCleaned } = createCachedSleeveTextureLoader(
    loadingManager,
    () => {
      startedLoads += 1;
    },
    Boolean(heroClaim),
  );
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
  // For opaque sleeve grid tiles (photographed strictly from -Z), skip building
  // the completely occluded inner card meshes.
  const isOpaqueTileOnly =
    Boolean(options.tileFraming) &&
    spec.finishKind !== "clear-rigid-toploader" &&
    spec.finishKind !== "bare-card";
  if (!isOpaqueTileOnly) {
    const cardShape = createCardSilhouette(CARD_WIDTH, CARD_HEIGHT, 0.12);
    const cardStock = new THREE.Mesh(
      trackGeo(createCardStockGeometry(cardShape)),
      trackMat(
        new THREE.MeshStandardMaterial({ color: 0x16181f, roughness: 0.6 }),
      ),
    );
    root.add(cardStock);

    const cardFaceGeo = trackGeo(
      createMappedFaceGeometry(cardShape, CARD_WIDTH, CARD_HEIGHT, 14),
    );
    ensureUv2(cardFaceGeo);
    // Tile thumbnails only photograph the reverse (-Z); skip loading the hidden front
    // card face unless the sleeve is transparent.
    if (!options.tileFraming || spec.finishKind === "clear-rigid-toploader") {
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
      loadCleaned(corsCardFaceUrl, (tex: THREE.Texture) => {
        if (disposed) return;
        cardFrontMat.map = tex;
        cardFrontMat.needsUpdate = true;
        bumpActive(350);
      });
      const cardFrontMesh = new THREE.Mesh(cardFaceGeo, cardFrontMat);
      cardFrontMesh.position.z = 0.0072 * CARD_THICKNESS_SCALE + 0.002;
      root.add(cardFrontMesh);
    }

    // Opaque sleeves have a full backing panel. Only load exposed card prints.
    if (
      spec.finishKind === "bare-card" ||
      spec.finishKind === "clear-rigid-toploader"
    ) {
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
        loadCleaned(corsMagicUrl, (tex: THREE.Texture) => {
          if (disposed) return;
          cardBackMat.map = tex;
          cardBackMat.needsUpdate = true;
          bumpActive(350);
        });
      } else if (effectiveBackStyle === "spellwake-gilded-store") {
        applyCollectorPbr(
          cardBackMat,
          "spellwake_gilded_flagship",
          loader,
          trackTex,
          dynUniforms,
        );
      } else if (isPatreonTierSlug(effectiveBackStyle)) {
        applyPatreonPrint(
          cardBackMat,
          effectiveBackStyle,
          "back",
          loadPanel,
          dynUniforms,
        );
      } else if (effectiveBackStyle === "spellwake-midnight-default") {
        applyMidnightPrint(cardBackMat, "back", loadPanel);
      }

      const cardBackMesh = new THREE.Mesh(cardFaceGeo, cardBackMat);
      cardBackMesh.rotation.y = Math.PI;
      cardBackMesh.position.z = -(0.0072 * CARD_THICKNESS_SCALE + 0.002);
      root.add(cardBackMesh);
    }
  }

  // 2. REAL 3D SLEEVE SHELL
  if (spec.finishKind === "clear-rigid-toploader") {
    const toploader = createSeamlessRigidToploaderGroup(trackGeo, trackMat);
    root.add(toploader);
  } else if (spec.finishKind !== "bare-card") {
    let filmFaceGeo: THREE.BufferGeometry;
    let filmStockGeo: THREE.BufferGeometry;
    let pinchedSeamGeo: THREE.BufferGeometry;
    let backZ: number;
    let frontZ: number;
    if (options.tileFraming) {
      // Reuse shared tile geometries across all gallery thumbnails (no per-tile ExtrudeGeometry rebuild).
      const sharedGeos = getSharedTileSleeveGeometries();
      filmFaceGeo = sharedGeos.filmFaceGeo;
      filmStockGeo = sharedGeos.filmStockGeo;
      pinchedSeamGeo = sharedGeos.pinchedSeamGeo;
      backZ = sharedGeos.backZ;
      frontZ = sharedGeos.frontZ;
    } else {
      const sleeveShape = createCardSilhouette(
        SLEEVE_WIDTH,
        SLEEVE_HEIGHT,
        SLEEVE_CORNER_RADIUS,
      );
      const contour = sleeveShape.getPoints(32);
      const panelScaleX = 2.52 / SLEEVE_WIDTH;
      const panelScaleY = (3.55 + SLEEVE_HEIGHT) / 2 / SLEEVE_HEIGHT;
      const panelOffsetY = (SLEEVE_HEIGHT - 3.55) / 4;
      backZ = -0.017;
      frontZ = 0.015;

      filmFaceGeo = trackGeo(
        createMappedFaceGeometry(sleeveShape, SLEEVE_WIDTH, SLEEVE_HEIGHT, 20),
      );
      ensureUv2(filmFaceGeo);
      filmFaceGeo.scale(panelScaleX, panelScaleY, 1);
      filmFaceGeo.translate(0, panelOffsetY, 0);

      filmStockGeo = trackGeo(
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

      pinchedSeamGeo = trackGeo(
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
    }

    const premiumCfg =
      spec.finishKind === "premium-pbr" && spec.premiumSlug
        ? PREMIUM_SLEEVE_CONFIGS[spec.premiumSlug]
        : null;
    const patreonCfg =
      spec.finishKind === "patreon-print" && spec.patreonTier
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

    if (!options.tileFraming) {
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
    }

    let backPanel: THREE.Material;
    if (pressed) {
      backPanel = trackMat(
        specialtyMaterial(
          pressed.mode,
          loadPanel(pressed.ink),
          loadPanel(pressed.relief),
        ),
      );
    } else {
      const backMat = trackMat(new THREE.MeshPhysicalMaterial());
      if (spec.finishKind === "premium-pbr" && spec.premiumSlug && premiumCfg) {
        applyCollectorPbr(backMat, spec.premiumSlug, loader, trackTex, dynUniforms);
      } else {
        const kind = sleeveFilmKind(spec);
        if (!kind) throw new Error("Missing sleeve film for " + spec.id);
        const { film, ready } = studioSleeveFilm(kind);
        const key = "sleeve-film/" + kind;
        startedLoads += 1;
        loadingManager.itemStart(key);
        void ready.then(
          () => loadingManager.itemEnd(key),
          (error: Error) => {
            loadingManager.itemError(error.message);
            loadingManager.itemEnd(key);
          },
        );
        applyOpaqueSleeve(backMat, spec, film, dynUniforms, loadPanel);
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

  if (startedLoads === 0) {
    texturesLoaded = true;
  }

  const liveId = `sleeve-stage:${spec.id}:${Math.random().toString(36).slice(2)}`;
  let pointerMovingUntilMs = 0;
  const markInteracting = (cooldownMs = 320): void => {
    if (options.tileFraming || disposed) return;
    sharedWebGLStudio.setInteracting(liveId, true);
    if (interactionCooldownId !== null) {
      window.clearTimeout(interactionCooldownId);
      interactionCooldownId = null;
    }
    if (!orbitDragging) {
      interactionCooldownId = window.setTimeout(() => {
        interactionCooldownId = null;
        if (!orbitDragging && !disposed) {
          sharedWebGLStudio.setInteracting(liveId, false);
          // Render one crisp settled frame at full preview DPR once motion ends.
          bumpActive(120);
        }
      }, cooldownMs);
    }
  };
  const onControlsStart = (): void => {
    orbitDragging = true;
    targetHoverX = 0;
    targetHoverY = 0;
    if (interactionCooldownId !== null) {
      window.clearTimeout(interactionCooldownId);
      interactionCooldownId = null;
    }
    if (!options.tileFraming) sharedWebGLStudio.setInteracting(liveId, true);
    bumpActive(600);
  };
  const onControlsEnd = (): void => {
    orbitDragging = false;
    markInteracting(260);
    bumpActive(600);
  };
  const onControlsChange = (): void => bumpActive(450);
  controls?.addEventListener("start", onControlsStart);
  controls?.addEventListener("end", onControlsEnd);
  controls?.addEventListener("change", onControlsChange);
  const onCanvasInteract = (): void => {
    pointerMovingUntilMs = performance.now() + 260;
    markInteracting(320);
    bumpActive(520);
  };
  if (!options.tileFraming) {
    displayCanvas.addEventListener("pointermove", onCanvasInteract);
    displayCanvas.addEventListener("pointerdown", onCanvasInteract);
    displayCanvas.addEventListener("wheel", onCanvasInteract, { passive: true });
  }

  const initRenderer = heroClaim
    ? heroClaim.renderer
    : sharedWebGLStudio.getRenderer();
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

  const isFrameActive = (): boolean => {
    if (disposed || !compiled) return false;
    if (options.tileFraming) {
      return (
        texturesLoaded &&
        !sharedWebGLStudio.isInteracting() &&
        displayCanvas.dataset.blitted !== "1"
      );
    }
    if (typeof document !== "undefined" && document.hidden) {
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
  };

  const renderFrame = (dtSec: number): void => {
    if (disposed) return;
    const dt = Math.min(dtSec, 0.05);

    if (cameraGoal && controls) {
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
    } else if (options.hoverTilt && !options.tileFraming) {
      const follow = Math.min(1, dt * 8);
      root.rotation.x += (targetHoverX - root.rotation.x) * follow;
      root.rotation.y += (targetHoverY - root.rotation.y) * follow;
    }

    controls?.update();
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

    if (heroClaim) {
      const heroDpr = Math.min(
        typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1,
        1.5,
      );
      heroClaim.render(scene, camera, curWidth, curHeight, heroDpr, 1.14);
      return;
    }

    const activelyMoving =
      orbitDragging ||
      autoRotate ||
      cameraGoal !== null ||
      performance.now() < pointerMovingUntilMs ||
      (options.hoverTilt &&
        (Math.abs(targetHoverX - root.rotation.x) > 0.004 ||
          Math.abs(targetHoverY - root.rotation.y) > 0.004));
    const dpr = options.tileFraming
      ? 1
      : activelyMoving
        ? 1
        : sharedWebGLStudio.previewDpr(false);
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
  };

  let heroRafId: number | null = null;
  let heroLastMs = performance.now();
  const tickHero = (nowMs: number): void => {
    heroRafId = null;
    if (disposed || !heroClaim) return;
    const dtSec = Math.min(Math.max((nowMs - heroLastMs) / 1000, 0.001), 0.1);
    heroLastMs = nowMs;
    if (!isFrameActive()) return;
    renderFrame(dtSec);
    if (isFrameActive()) {
      heroRafId = window.requestAnimationFrame(tickHero);
    }
  };
  wakeHeroLoop = (): void => {
    if (!heroClaim || disposed || heroRafId !== null) return;
    heroLastMs = performance.now();
    heroRafId = window.requestAnimationFrame(tickHero);
  };

  const unregisterLive =
    options.directTileCapture
      ? () => {}
      : heroClaim
        ? () => {
            if (heroRafId !== null) {
              window.cancelAnimationFrame(heroRafId);
              heroRafId = null;
            }
          }
        : sharedWebGLStudio.registerLive({
            id: liveId,
            isActive: isFrameActive,
            render: (_renderer, _nowMs, dtSec) => renderFrame(dtSec),
          });

  const onResize = (): void => {
    if (disposed) return;
    cachedRect = null;
    curWidth = Math.max(120, container.clientWidth || options.width || 320);
    curHeight = Math.max(120, container.clientHeight || height);
    camera.aspect = curWidth / curHeight;
    camera.updateProjectionMatrix();
    if (!userInteracted) {
      const nextPose = resolvePresetPose(activePreset, camera.aspect);
      camera.position.copy(nextPose.pos);
      if (controls) {
        controls.target.copy(nextPose.target);
        controls.update();
      } else {
        camera.lookAt(nextPose.target);
      }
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
    ...(options.directTileCapture
      ? {
          captureBitmap: (): Promise<ImageBitmap | null> => {
            if (disposed) return Promise.resolve(null);
            camera.updateMatrixWorld();
            root.updateMatrixWorld();
            dynUniforms.uTime.value = 0;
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
            const vp = sharedWebGLStudio.prepareViewport(curWidth, curHeight);
            if (!vp) return Promise.resolve(null);
            const { renderer, pixelW, pixelH, srcY } = vp;
            renderer.toneMappingExposure = 1.14;
            camera.aspect = curWidth / Math.max(curHeight, 1);
            camera.updateProjectionMatrix();
            renderer.render(scene, camera);
            return sharedWebGLStudio
              .captureRegionBitmap(pixelW, pixelH, srcY)
              .catch(() => null);
          },
        }
      : {}),
    dispose() {
      if (disposed) return;
      disposed = true;
      if (interactionCooldownId !== null) {
        window.clearTimeout(interactionCooldownId);
        interactionCooldownId = null;
      }
      if (!options.tileFraming) sharedWebGLStudio.setInteracting(liveId, false);
      unregisterLive();
      ro?.disconnect();
      controls?.removeEventListener("start", onControlsStart);
      controls?.removeEventListener("end", onControlsEnd);
      controls?.removeEventListener("change", onControlsChange);
      if (!options.tileFraming) {
        displayCanvas.removeEventListener("pointermove", onCanvasInteract);
        displayCanvas.removeEventListener("pointerdown", onCanvasInteract);
        displayCanvas.removeEventListener("wheel", onCanvasInteract);
      }
      if (options.hoverTilt && !options.tileFraming) {
        displayCanvas.removeEventListener("pointerenter", onPointerEnter);
        displayCanvas.removeEventListener("pointerdown", onPointerDown);
        window.removeEventListener("pointerup", onPointerUp);
        displayCanvas.removeEventListener("pointermove", onPointerMove);
        displayCanvas.removeEventListener("pointerleave", onPointerLeave);
      }
      controls?.removeEventListener("start", stopTween);
      controls?.dispose();
      for (const g of disposableGeometries) g.dispose();
      for (const m of disposableMaterials) m.dispose();
      if (heroClaim) {
        heroClaim.release();
      } else {
        displayCanvas.remove();
      }
    },
  };
}

const SLEEVE_TILE_BITMAP_CACHE = new Map<string, ImageBitmap>();
type SleeveTileBitmapInflightEntry = {
  promise: Promise<ImageBitmap | null>;
  activeCallers: number;
  abortAll: () => void;
};
const SLEEVE_TILE_BITMAP_INFLIGHT = new Map<string, SleeveTileBitmapInflightEntry>();

/**
 * Render an exact 3D studio still of any sleeve or card back as a GPU-backed
 * `ImageBitmap` (zero synchronous `canvas.toDataURL` WebP encoding stalls on
 * the main thread).
 */
export function renderCosmeticSleeveTileBitmap3D(
  spec: CosmeticSleeve3DSpec,
  options: {
    cardFaceUrl: string;
    magicBackUrl: string;
    cardBackStyle: CardBack3DStyle;
    width?: number;
    height?: number;
    signal?: AbortSignal;
  },
): Promise<ImageBitmap | null> {
  if (options.signal?.aborted) return Promise.resolve(null);
  if (typeof createImageBitmap !== "function") return Promise.resolve(null);
  const width = options.width ?? 160;
  const height = options.height ?? 224;
  const cardBackStyle: CardBack3DStyle =
    spec.defaultBackStyle ?? options.cardBackStyle;
  const key = `${spec.id}:${cardBackStyle}:${options.magicBackUrl}:${width}x${height}`;
  const cached = SLEEVE_TILE_BITMAP_CACHE.get(key);
  if (cached) return Promise.resolve(cached);

  let entry = SLEEVE_TILE_BITMAP_INFLIGHT.get(key);
  if (!entry) {
    let abortAllFn = (): void => {};
    let abortedAll = false;

    const promise = new Promise<ImageBitmap | null>((resolve) => {
      if (
        abortedAll ||
        typeof document === "undefined" ||
        !sharedWebGLStudio.getRenderer()
      ) {
        resolve(null);
        return;
      }
      // Load textures in parallel across near-viewport tiles; only the ~1-2ms
      // GPU render + bitmap capture runs through `sharedWebGLStudio.enqueueStill`.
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
      };
      abortAllFn = abortEarly;

      const capture = (): void => {
        if (finished) return;
        finished = true;
        if (timeoutId !== null) window.clearTimeout(timeoutId);
        sharedWebGLStudio.enqueueStill(() => {
          if (abortedAll || !handle?.captureBitmap) {
            handle?.dispose();
            resolve(null);
            return;
          }
          void handle.captureBitmap().then((bitmap) => {
            if (bitmap && !abortedAll) {
              SLEEVE_TILE_BITMAP_CACHE.set(key, bitmap);
              resolve(bitmap);
            } else {
              bitmap?.close();
              resolve(null);
            }
            handle?.dispose();
          });
        });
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
        directTileCapture: true,
        width,
        height,
        onTexturesLoaded: capture,
      });
      timeoutId = window.setTimeout(abortEarly, 15000);
    }).finally(() => {
      SLEEVE_TILE_BITMAP_INFLIGHT.delete(key);
    });

    entry = {
      promise,
      activeCallers: 0,
      abortAll: () => {
        abortedAll = true;
        abortAllFn();
      },
    };
    SLEEVE_TILE_BITMAP_INFLIGHT.set(key, entry);
  }

  const sharedEntry = entry;
  sharedEntry.activeCallers += 1;
  const callerSignal = options.signal;
  if (!callerSignal) {
    return sharedEntry.promise;
  }

  return new Promise<ImageBitmap | null>((resolve) => {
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
          await new Promise<void>((r) => window.setTimeout(r, 32));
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
                    // Defer the synchronous canvas encode into the shared studio's
                    // idle still queue so it never steals frames during a drag.
                    sharedWebGLStudio.enqueueStill(() => {
                      let dataUrl: string | null = null;
                      if (!abortedAll) {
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
                      }
                      handle?.dispose();
                      resolve(dataUrl);
                      done();
                    });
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
