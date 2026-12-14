import { spellwakePaths } from "./spellwake-paths";
import * as THREE from "three";

import { mergeGeometries } from "three/addons/utils/BufferGeometryUtils.js";
import { type Model3DSubject } from "@spellwake/stage-3d";

// =============================================================================
// 1. PUBLIC TYPES & CANONICAL 18-SET DICE CATALOG
// =============================================================================

export type Dice3DArchetype =
  | "solid"
  | "moonstone"
  | "labradorite"
  | "dichroic"
  | "liquid-core"
  | "living-flame"
  | "filigree-cage"
  | "astrolabe-cage";

export type Dice3DCategory =
  | "Free Default"
  | "Patreon Tier I"
  | "Patreon Tier II"
  | "Patreon Tier III"
  | "Patreon Tier IV"
  | "Patreon Tier V"
  | "Store";

export type Dice3DEmblemKind =
  | "spellwake-logo"
  | "sovereign"
  | "flame-crest"
  | "astral-compass"
  | "relic-star"
  | "lunar-crescent"
  | "prism-diamond"
  | "nebula-sunburst"
  | "sovereign-crown"
  | "astrolabe-star";

type SurfaceStyle =
  "ivory" | "slate" | "marble" | "onyx" | "moonstone" | "labradorite" | "glass";

type CoinPattern =
  "none" | "ember" | "nebula" | "labradorite" | "ivory" | "marble" | "onyx";

type DiceAtlasConfig = {
  seed: number;
  surfaceStyle: SurfaceStyle;
  baseColor: string;
  baseRoughness: number;
  baseMetalness: number;
  baseTransmission?: number;
  inkColor: string;
  inkOutline?: string;
  inkRim?: string;
  inkRoughness?: number;
  inkMetalness?: number;
  inkTransmission?: number;
  borderPatina?: string;
  face20Emblem: Dice3DEmblemKind;
  face20Accent?: string;
  face20Scale?: number;
  normalStrength?: number;
};

type DiceCoinConfig = {
  seed: number;
  headsEmblem: Dice3DEmblemKind;
  faceColor: string;
  faceInnerColor: string;
  facePattern?: CoinPattern;
  faceRoughness?: number;
  faceMetalness?: number;
  rimColor: string;
  collarColor: string;
  rimRoughness?: number;
  rimMetalness?: number;
  innerRingColor: string;
  emblemColor: string;
  emblemAccent?: string;
  emblemShadow?: string;
  emblemMetalness?: number;
  emblemRoughness?: number;
  clearcoat?: number;
  clearcoatRoughness?: number;
  emissiveColor?: string;
  emissiveIntensity?: number;
  iridescence?: number;
  iridescenceIOR?: number;
  iridescenceThicknessRange?: [number, number];
  shader?: "moonstone" | "labradorite" | "dichroic";
};

export type CosmeticDice3DSpec = {
  /** Canonical catalogue ID from cosmetics-manifest.json */
  id: string;
  /** Short slug matching workbench preset IDs */
  slug: string;
  name: string;
  subtitle: string;
  category: Dice3DCategory;
  price: string;
  badge: string;
  glowHex: string;
  archetype: Dice3DArchetype;
  atlas?: DiceAtlasConfig;
  coin: DiceCoinConfig;
  /** Material tuning for solid/gem/glass dice */
  material?: {
    clearcoat?: number;
    clearcoatRoughness?: number;
    emissiveHex?: string;
    emissiveUseMap?: boolean;
    emissiveIntensity?: number;
    sheen?: number;
    sheenRoughness?: number;
    sheenColorHex?: number;
    iridescence?: number;
    iridescenceIOR?: number;
    iridescenceThicknessRange?: [number, number];
    transmission?: number;
    ior?: number;
    thickness?: number;
    attenuationColorHex?: number;
    attenuationDistance?: number;
    envMapIntensity?: number;
    pointLightHex?: number;
    pointLightIntensity?: number;
    gemBevel?: boolean;
  };
  /** Cage tuning for hollow filigree / astrolabe cages */
  cage?: {
    primaryColorHex: number;
    primaryMetalness: number;
    primaryRoughness: number;
    trimColorHex: number;
    trimMetalness: number;
    trimRoughness: number;
    badgeStyle: "filigree" | "astrolabe";
    face20Emblem: Dice3DEmblemKind;
    face20Accent: string;
    coreKind: "ruby" | "sapphire-astrolabe" | "amethyst-astrolabe";
    pointLightHex: number;
    pointLightIntensity: number;
  };
  /** Liquid core palette overrides */
  liquidCore?: {
    heartColor: [number, number, number];
    pointLightHex: number;
    pointLightIntensity: number;
  };
};

export const ALL_COSMETIC_DICE_3D_SPECS: readonly CosmeticDice3DSpec[] = [
  // ---- 2 FREE DEFAULT DICE SETS ----
  {
    id: "default-dice-classic-cream",
    slug: "classic-cream-set",
    name: "Classic Cream Full Set",
    subtitle: "d2 Coin + d4–d20 · Plain Tabletop Resin",
    category: "Free Default",
    price: "Free",
    badge: "Free Default",
    glowHex: "#d8c49e",
    archetype: "solid",
    atlas: {
      seed: 11,
      surfaceStyle: "ivory",
      baseColor: "#ece2ce",
      baseRoughness: 0.34,
      baseMetalness: 0.04,
      inkColor: "#3a2a1c",
      inkOutline: "rgba(255, 250, 238, 0.45)",
      inkRim: "#5a422c",
      inkRoughness: 0.38,
      inkMetalness: 0.28,
      borderPatina: "rgba(160, 134, 98, 0.28)",
      face20Emblem: "spellwake-logo",
      face20Scale: 0.92,
      normalStrength: 4.8,
    },
    material: {
      clearcoat: 0.42,
      clearcoatRoughness: 0.22,
    },
    coin: {
      seed: 101,
      headsEmblem: "sovereign",
      faceColor: "#e4d7be",
      faceInnerColor: "#f6eee0",
      facePattern: "ivory",
      faceRoughness: 0.34,
      faceMetalness: 0.06,
      rimColor: "#c5a264",
      collarColor: "#e6c88a",
      rimRoughness: 0.26,
      rimMetalness: 0.9,
      innerRingColor: "#8b6c3e",
      emblemColor: "#463322",
      emblemShadow: "rgba(255, 250, 240, 0.55)",
      emblemMetalness: 0.45,
      emblemRoughness: 0.32,
      clearcoat: 0.42,
    },
  },
  {
    id: "default-dice-classic-charcoal",
    slug: "classic-charcoal-set",
    name: "Classic Charcoal Full Set",
    subtitle: "d2 Coin + d4–d20 · Plain Tabletop Resin",
    category: "Free Default",
    price: "Free",
    badge: "Free Default",
    glowHex: "#8ea0bc",
    archetype: "solid",
    atlas: {
      seed: 22,
      surfaceStyle: "slate",
      baseColor: "#252e3d",
      baseRoughness: 0.4,
      baseMetalness: 0.08,
      inkColor: "#e8c888",
      inkOutline: "rgba(6, 10, 18, 0.78)",
      inkRim: "#fff0c2",
      inkRoughness: 0.24,
      inkMetalness: 0.86,
      borderPatina: "rgba(216, 184, 118, 0.24)",
      face20Emblem: "spellwake-logo",
      face20Scale: 0.92,
      normalStrength: 4.8,
    },
    material: {
      clearcoat: 0.28,
      clearcoatRoughness: 0.26,
    },
    coin: {
      seed: 102,
      headsEmblem: "sovereign",
      faceColor: "#1f2734",
      faceInnerColor: "#2e394c",
      faceRoughness: 0.38,
      faceMetalness: 0.12,
      rimColor: "#8f99a8",
      collarColor: "#d9bd82",
      rimRoughness: 0.26,
      rimMetalness: 0.92,
      innerRingColor: "#d9bd82",
      emblemColor: "#ebd094",
      emblemShadow: "rgba(5, 8, 14, 0.85)",
      emblemMetalness: 0.9,
      emblemRoughness: 0.22,
      clearcoat: 0.35,
    },
  },

  // ---- 5 PATREON TIER DICE SETS ----
  {
    id: "patreon-01-initiate-dice",
    slug: "01-initiate",
    name: "Initiate First Spark Dice (Full Set)",
    subtitle:
      "Smoked slate-stone beveled dice with V-carved antique-brass numerals and amber spark 20",
    category: "Patreon Tier I",
    price: "Patreon Tier I",
    badge: "Patreon Tier I",
    glowHex: "#f2a944",
    archetype: "solid",
    atlas: {
      seed: 201,
      surfaceStyle: "slate",
      baseColor: "#1b243b",
      baseRoughness: 0.38,
      baseMetalness: 0.1,
      inkColor: "#e2be78",
      inkOutline: "rgba(8, 11, 20, 0.82)",
      inkRim: "#ffd88c",
      inkRoughness: 0.22,
      inkMetalness: 0.9,
      borderPatina: "rgba(226, 190, 120, 0.34)",
      face20Emblem: "astral-compass",
      face20Accent: "#f2a944",
      face20Scale: 0.96,
      normalStrength: 5.0,
    },
    material: {
      clearcoat: 0.24,
      clearcoatRoughness: 0.28,
      emissiveHex: "#c97a20",
      emissiveUseMap: true,
      emissiveIntensity: 0.18,
    },
    coin: {
      seed: 201,
      headsEmblem: "astral-compass",
      faceColor: "#182036",
      faceInnerColor: "#253352",
      faceRoughness: 0.34,
      faceMetalness: 0.14,
      rimColor: "#b79156",
      collarColor: "#e2be78",
      rimRoughness: 0.24,
      rimMetalness: 0.92,
      innerRingColor: "#d9b778",
      emblemColor: "#f0d28c",
      emblemAccent: "#f2a944",
      emblemShadow: "rgba(6, 9, 18, 0.86)",
      emblemMetalness: 0.92,
      emblemRoughness: 0.2,
      clearcoat: 0.32,
      emissiveColor: "#422408",
      emissiveIntensity: 0.24,
    },
  },
  {
    id: "patreon-02-adept-dice",
    slug: "02-adept",
    name: "Adept Moonstone Rune Dice (Full Set)",
    subtitle:
      "Translucent twilight-teal Moonstone dice with ice-blue adularescent schiller and sterling inlay",
    category: "Patreon Tier II",
    price: "Patreon Tier II",
    badge: "Patreon Tier II",
    glowHex: "#54d4ff",
    archetype: "moonstone",
    atlas: {
      seed: 202,
      surfaceStyle: "moonstone",
      baseColor: "#4d7d96",
      baseRoughness: 0.14,
      baseMetalness: 0.06,
      inkColor: "#e8f4ff",
      inkOutline: "rgba(10, 26, 40, 0.85)",
      inkRim: "#ffffff",
      inkRoughness: 0.16,
      inkMetalness: 0.94,
      face20Emblem: "lunar-crescent",
      face20Scale: 0.98,
      normalStrength: 5.0,
    },
    material: {
      clearcoat: 1.0,
      clearcoatRoughness: 0.06,
      sheen: 1.0,
      sheenRoughness: 0.26,
      sheenColorHex: 0x62d8ff,
      iridescence: 0.85,
      iridescenceIOR: 1.54,
      iridescenceThicknessRange: [180, 480],
      gemBevel: true,
    },
    coin: {
      seed: 202,
      headsEmblem: "lunar-crescent",
      faceColor: "#2c556e",
      faceInnerColor: "#4d85a6",
      faceRoughness: 0.14,
      faceMetalness: 0.08,
      rimColor: "#a8bacd",
      collarColor: "#e4f2ff",
      rimRoughness: 0.18,
      rimMetalness: 0.95,
      innerRingColor: "#c8e8ff",
      emblemColor: "#f0f8ff",
      emblemShadow: "rgba(8, 20, 34, 0.8)",
      emblemMetalness: 0.94,
      emblemRoughness: 0.16,
      clearcoat: 1.0,
      clearcoatRoughness: 0.05,
      iridescence: 0.84,
      shader: "moonstone",
    },
  },
  {
    id: "patreon-03-mage-dice",
    slug: "03-mage",
    name: "Mage Stormglass Living-Core Dice (Full Set)",
    subtitle:
      "Borosilicate sapphire resin dice refracting a bottled spell-flame orb and starlight flakes",
    category: "Patreon Tier III",
    price: "Patreon Tier III",
    badge: "Patreon Tier III",
    glowHex: "#44b8ff",
    archetype: "liquid-core",
    atlas: {
      seed: 203,
      surfaceStyle: "glass",
      baseColor: "#78b4f4",
      baseRoughness: 0.02,
      baseMetalness: 0.0,
      baseTransmission: 1.0,
      inkColor: "#f5dc92",
      inkOutline: "rgba(8, 22, 52, 0.78)",
      inkRim: "#fff0be",
      inkRoughness: 0.16,
      inkMetalness: 0.94,
      inkTransmission: 0.0,
      face20Emblem: "nebula-sunburst",
      face20Accent: "#5ef6ff",
      face20Scale: 0.96,
      normalStrength: 4.6,
    },
    material: {
      transmission: 0.95,
      ior: 1.52,
      thickness: 1.15,
      attenuationColorHex: 0x0e2a78,
      attenuationDistance: 1.65,
      clearcoat: 1.0,
      clearcoatRoughness: 0.02,
      envMapIntensity: 1.2,
    },
    liquidCore: {
      heartColor: [0.85, 1.45, 2.2],
      pointLightHex: 0x3cb8ff,
      pointLightIntensity: 1.6,
    },
    coin: {
      seed: 203,
      headsEmblem: "nebula-sunburst",
      faceColor: "#0e1d4c",
      faceInnerColor: "#1b4494",
      facePattern: "nebula",
      faceRoughness: 0.12,
      faceMetalness: 0.12,
      rimColor: "#c8a258",
      collarColor: "#f0d48a",
      rimRoughness: 0.18,
      rimMetalness: 0.95,
      innerRingColor: "#5ef6ff",
      emblemColor: "#f5dc92",
      emblemAccent: "#5ef6ff",
      emblemShadow: "rgba(4, 10, 28, 0.85)",
      emblemMetalness: 0.94,
      emblemRoughness: 0.16,
      clearcoat: 1.0,
      clearcoatRoughness: 0.04,
      emissiveColor: "#0f245e",
      emissiveIntensity: 0.48,
    },
  },
  {
    id: "patreon-04-archmage-dice",
    slug: "04-archmage",
    name: "Archmage Astrolabe Cage Dice (Full Set)",
    subtitle:
      "Hollow platinum and champagne-gold cages housing 3 counter-rotating astrolabe rings and amethyst core",
    category: "Patreon Tier IV",
    price: "Patreon Tier IV",
    badge: "Patreon Tier IV",
    glowHex: "#b45aff",
    archetype: "astrolabe-cage",
    cage: {
      primaryColorHex: 0xdce4f0,
      primaryMetalness: 0.96,
      primaryRoughness: 0.18,
      trimColorHex: 0xe8c987,
      trimMetalness: 0.95,
      trimRoughness: 0.2,
      badgeStyle: "astrolabe",
      face20Emblem: "astrolabe-star",
      face20Accent: "#c878ff",
      coreKind: "amethyst-astrolabe",
      pointLightHex: 0xb45aff,
      pointLightIntensity: 1.8,
    },
    coin: {
      seed: 204,
      headsEmblem: "astrolabe-star",
      faceColor: "#161124",
      faceInnerColor: "#2a1b4a",
      faceRoughness: 0.22,
      faceMetalness: 0.34,
      rimColor: "#c4cddc",
      collarColor: "#e8c987",
      rimRoughness: 0.18,
      rimMetalness: 0.96,
      innerRingColor: "#e8c987",
      emblemColor: "#f0d698",
      emblemAccent: "#c878ff",
      emblemShadow: "rgba(8, 4, 18, 0.88)",
      emblemMetalness: 0.95,
      emblemRoughness: 0.18,
      clearcoat: 0.65,
      emissiveColor: "#260c44",
      emissiveIntensity: 0.42,
    },
  },
  {
    id: "patreon-05-benefactor-dice",
    slug: "05-benefactor",
    name: "Benefactor 24k Ruby Relic Dice (Full Set)",
    subtitle:
      "Cast 24k gold and obsidian hollow relic cages cradling faceted pigeon-blood ruby and ember heart",
    category: "Patreon Tier V",
    price: "Patreon Tier V",
    badge: "Patreon Tier V",
    glowHex: "#e61938",
    archetype: "filigree-cage",
    cage: {
      primaryColorHex: 0xdfb256,
      primaryMetalness: 0.97,
      primaryRoughness: 0.18,
      trimColorHex: 0x2a0c14,
      trimMetalness: 0.82,
      trimRoughness: 0.24,
      badgeStyle: "filigree",
      face20Emblem: "sovereign-crown",
      face20Accent: "#ff2442",
      coreKind: "ruby",
      pointLightHex: 0xe60828,
      pointLightIntensity: 2.1,
    },
    coin: {
      seed: 205,
      headsEmblem: "sovereign-crown",
      faceColor: "#22060d",
      faceInnerColor: "#540818",
      faceRoughness: 0.2,
      faceMetalness: 0.18,
      rimColor: "#dfb256",
      collarColor: "#ffe08a",
      rimRoughness: 0.18,
      rimMetalness: 0.97,
      innerRingColor: "#f2ce74",
      emblemColor: "#ffe296",
      emblemAccent: "#ff2442",
      emblemShadow: "rgba(10, 2, 4, 0.9)",
      emblemMetalness: 0.96,
      emblemRoughness: 0.16,
      clearcoat: 0.9,
      emissiveColor: "#32040c",
      emissiveIntensity: 0.48,
    },
  },

  // ---- 11 PAID STORE DICE SETS (2 STONE + 9 EXOTIC #dice-v2) ----
  {
    id: "store-dice-molten-ember-obsidian",
    slug: "molten-ember-obsidian",
    name: "Molten Ember Obsidian (Full Set)",
    subtitle:
      "Volcanic obsidian-basalt dice with glowing molten amber recessed numerals",
    category: "Store",
    price: "$1.99",
    badge: "Store",
    glowHex: "#ff5c1a",
    archetype: "solid",
    atlas: {
      seed: 91,
      surfaceStyle: "slate",
      baseColor: "#19161a",
      baseRoughness: 0.36,
      baseMetalness: 0.14,
      inkColor: "#ff9e3d",
      inkOutline: "rgba(255, 76, 14, 0.72)",
      inkRim: "#ffd078",
      inkRoughness: 0.22,
      inkMetalness: 0.45,
      borderPatina: "rgba(255, 92, 24, 0.28)",
      face20Emblem: "flame-crest",
      face20Accent: "#ff4808",
      normalStrength: 5.4,
    },
    material: {
      clearcoat: 0.52,
      clearcoatRoughness: 0.22,
      emissiveHex: "#ff5210",
      emissiveUseMap: true,
      emissiveIntensity: 0.58,
      pointLightHex: 0xff5a14,
      pointLightIntensity: 1.4,
    },
    coin: {
      seed: 901,
      headsEmblem: "flame-crest",
      faceColor: "#141114",
      faceInnerColor: "#2e1510",
      facePattern: "ember",
      faceRoughness: 0.34,
      faceMetalness: 0.16,
      rimColor: "#3a2520",
      collarColor: "#ff9038",
      rimRoughness: 0.24,
      rimMetalness: 0.86,
      innerRingColor: "#ff8630",
      emblemColor: "#ffb84d",
      emblemAccent: "#ff4808",
      emblemShadow: "rgba(10, 4, 2, 0.88)",
      emblemMetalness: 0.78,
      emblemRoughness: 0.22,
      clearcoat: 0.65,
      emissiveColor: "#5e1c04",
      emissiveIntensity: 0.62,
    },
  },
  {
    id: "store-dice-white-marble",
    slug: "white-marble-set",
    name: "White Marble Full Set",
    subtitle: "d2 Coin + d4–d20 · Veined Carrara & Gold",
    category: "Store",
    price: "$2.49",
    badge: "Store",
    glowHex: "#e6d8bc",
    archetype: "solid",
    atlas: {
      seed: 31,
      surfaceStyle: "marble",
      baseColor: "#f2efe9",
      baseRoughness: 0.18,
      baseMetalness: 0.05,
      inkColor: "#cfa44a",
      inkOutline: "rgba(80, 62, 34, 0.42)",
      inkRim: "#f2d688",
      inkRoughness: 0.18,
      inkMetalness: 0.94,
      borderPatina: "rgba(186, 152, 92, 0.30)",
      face20Emblem: "spellwake-logo",
      face20Scale: 0.94,
      normalStrength: 4.8,
    },
    material: {
      clearcoat: 0.86,
      clearcoatRoughness: 0.08,
    },
    coin: {
      seed: 301,
      headsEmblem: "sovereign",
      faceColor: "#ece8e0",
      faceInnerColor: "#faf8f4",
      facePattern: "marble",
      faceRoughness: 0.18,
      faceMetalness: 0.06,
      rimColor: "#cfa44a",
      collarColor: "#f2d688",
      rimRoughness: 0.2,
      rimMetalness: 0.95,
      innerRingColor: "#cfa44a",
      emblemColor: "#c89a3c",
      emblemShadow: "rgba(96, 82, 62, 0.45)",
      emblemMetalness: 0.94,
      emblemRoughness: 0.18,
      clearcoat: 0.85,
    },
  },
  {
    id: "store-dice-dark-onyx",
    slug: "dark-onyx-set",
    name: "Dark Onyx Full Set",
    subtitle: "d2 Coin + d4–d20 · Gold-Veined Black Onyx",
    category: "Store",
    price: "$2.49",
    badge: "Store",
    glowHex: "#d4b36a",
    archetype: "solid",
    atlas: {
      seed: 32,
      surfaceStyle: "onyx",
      baseColor: "#121318",
      baseRoughness: 0.14,
      baseMetalness: 0.08,
      inkColor: "#e8c46c",
      inkOutline: "rgba(4, 4, 8, 0.85)",
      inkRim: "#fff0b8",
      inkRoughness: 0.16,
      inkMetalness: 0.96,
      borderPatina: "rgba(212, 179, 106, 0.36)",
      face20Emblem: "spellwake-logo",
      face20Scale: 0.94,
      normalStrength: 5.0,
    },
    material: {
      clearcoat: 0.95,
      clearcoatRoughness: 0.06,
    },
    coin: {
      seed: 302,
      headsEmblem: "sovereign",
      faceColor: "#101116",
      faceInnerColor: "#20222b",
      facePattern: "onyx",
      faceRoughness: 0.14,
      faceMetalness: 0.1,
      rimColor: "#cfa44a",
      collarColor: "#f5dc92",
      rimRoughness: 0.18,
      rimMetalness: 0.96,
      innerRingColor: "#e8c46c",
      emblemColor: "#f5dc92",
      emblemShadow: "rgba(0, 0, 0, 0.9)",
      emblemMetalness: 0.96,
      emblemRoughness: 0.16,
      clearcoat: 0.95,
    },
  },
  {
    id: "store-dice-astral-brass-enamel",
    slug: "astral-brass-enamel",
    name: "Astral Brass Enamel (Full Set)",
    subtitle:
      "CNC-machined brushed antique brass bevels framing midnight-indigo cloisonne enamel faces",
    category: "Store",
    price: "$2.49",
    badge: "Store",
    glowHex: "#d7b77c",
    archetype: "solid",
    atlas: {
      seed: 92,
      surfaceStyle: "slate",
      baseColor: "#14203e",
      baseRoughness: 0.22,
      baseMetalness: 0.12,
      inkColor: "#f2d488",
      inkOutline: "rgba(6, 10, 22, 0.80)",
      inkRim: "#fff0ba",
      inkRoughness: 0.18,
      inkMetalness: 0.96,
      borderPatina: "rgba(232, 200, 124, 0.78)",
      face20Emblem: "astral-compass",
      face20Accent: "#18284e",
      face20Scale: 0.94,
      normalStrength: 5.0,
    },
    material: {
      clearcoat: 0.68,
      clearcoatRoughness: 0.1,
    },
    coin: {
      seed: 902,
      headsEmblem: "astral-compass",
      faceColor: "#121d38",
      faceInnerColor: "#1d2e56",
      faceRoughness: 0.18,
      faceMetalness: 0.16,
      rimColor: "#c8a258",
      collarColor: "#f0d48a",
      rimRoughness: 0.2,
      rimMetalness: 0.96,
      innerRingColor: "#e6c476",
      emblemColor: "#f5dc96",
      emblemAccent: "#18284e",
      emblemShadow: "rgba(4, 8, 18, 0.85)",
      emblemMetalness: 0.96,
      emblemRoughness: 0.18,
      clearcoat: 0.72,
      clearcoatRoughness: 0.1,
    },
  },
  {
    id: "store-dice-labradorite-relic",
    slug: "labradorite-relic",
    name: "Labradorite Relic (Full Set)",
    subtitle:
      "Smoky mineral stone with facet-selective peacock-teal and amber labradorescence",
    category: "Store",
    price: "$2.99",
    badge: "Store",
    glowHex: "#10d4ba",
    archetype: "labradorite",
    atlas: {
      seed: 44,
      surfaceStyle: "labradorite",
      baseColor: "#1b2028",
      baseRoughness: 0.16,
      baseMetalness: 0.12,
      inkColor: "#f7d98e",
      inkOutline: "rgba(4,6,10,0.88)",
      inkRim: "#fff0be",
      inkRoughness: 0.18,
      inkMetalness: 0.96,
      face20Emblem: "relic-star",
      face20Accent: "#18e6cc",
      face20Scale: 0.96,
      normalStrength: 5.2,
    },
    material: {
      clearcoat: 0.96,
      clearcoatRoughness: 0.09,
      iridescence: 0.58,
      iridescenceIOR: 1.56,
      iridescenceThicknessRange: [260, 560],
      gemBevel: true,
    },
    coin: {
      seed: 444,
      headsEmblem: "relic-star",
      faceColor: "#181e26",
      faceInnerColor: "#232e3b",
      facePattern: "labradorite",
      faceRoughness: 0.16,
      faceMetalness: 0.12,
      rimColor: "#b89652",
      collarColor: "#f0d084",
      rimRoughness: 0.22,
      rimMetalness: 0.95,
      innerRingColor: "#e8c470",
      emblemColor: "#f8dc92",
      emblemAccent: "#18e6cc",
      emblemShadow: "rgba(4, 6, 10, 0.84)",
      emblemMetalness: 0.96,
      emblemRoughness: 0.18,
      clearcoat: 0.95,
      clearcoatRoughness: 0.08,
      iridescence: 0.58,
      shader: "labradorite",
    },
  },
  {
    id: "store-dice-opalite-moonstone-store",
    slug: "opalite-moonstone-store",
    name: "Opalite Moonstone (Full Set)",
    subtitle:
      "Milky-opalite feldspar stone with silky ice-blue adularescent schiller",
    category: "Store",
    price: "$2.99",
    badge: "Store",
    glowHex: "#4ec2ff",
    archetype: "moonstone",
    atlas: {
      seed: 33,
      surfaceStyle: "moonstone",
      baseColor: "#92a9c4",
      baseRoughness: 0.13,
      baseMetalness: 0.04,
      inkColor: "#1b2840",
      inkOutline: "rgba(220,242,255,0.65)",
      inkRim: "#d0ebff",
      inkRoughness: 0.22,
      inkMetalness: 0.72,
      face20Emblem: "lunar-crescent",
      face20Scale: 0.98,
      normalStrength: 5.0,
    },
    material: {
      clearcoat: 1.0,
      clearcoatRoughness: 0.06,
      sheen: 1.0,
      sheenRoughness: 0.28,
      sheenColorHex: 0x7cd4ff,
      iridescence: 0.85,
      iridescenceIOR: 1.54,
      iridescenceThicknessRange: [180, 460],
      gemBevel: true,
    },
    coin: {
      seed: 333,
      headsEmblem: "lunar-crescent",
      faceColor: "#8ca8c8",
      faceInnerColor: "#bed6ee",
      faceRoughness: 0.14,
      faceMetalness: 0.06,
      rimColor: "#9ab6d8",
      collarColor: "#d6ebff",
      rimRoughness: 0.18,
      rimMetalness: 0.92,
      innerRingColor: "#203456",
      emblemColor: "#14223a",
      emblemShadow: "rgba(218, 240, 255, 0.55)",
      emblemMetalness: 0.72,
      emblemRoughness: 0.24,
      clearcoat: 1.0,
      clearcoatRoughness: 0.06,
      iridescence: 0.82,
      shader: "moonstone",
    },
  },
  {
    id: "store-dice-dichroic-prism-crystal",
    slug: "dichroic-prism-crystal",
    name: "Dichroic Prism Crystal (Full Set)",
    subtitle:
      "Smoky quartz prism dice shifting across emerald, cyan, violet, and rose-gold",
    category: "Store",
    price: "$3.49",
    badge: "Store",
    glowHex: "#62e8cc",
    archetype: "dichroic",
    atlas: {
      seed: 93,
      surfaceStyle: "moonstone",
      baseColor: "#3a3860",
      baseRoughness: 0.08,
      baseMetalness: 0.2,
      inkColor: "#f6fbff",
      inkOutline: "rgba(16, 12, 34, 0.85)",
      inkRim: "#ffffff",
      inkRoughness: 0.14,
      inkMetalness: 0.94,
      face20Emblem: "prism-diamond",
      face20Accent: "#4ee8d4",
      face20Scale: 0.98,
      normalStrength: 4.8,
    },
    material: {
      clearcoat: 1.0,
      clearcoatRoughness: 0.03,
      iridescence: 1.0,
      iridescenceIOR: 1.62,
      iridescenceThicknessRange: [180, 640],
      gemBevel: true,
    },
    coin: {
      seed: 903,
      headsEmblem: "prism-diamond",
      faceColor: "#2a2448",
      faceInnerColor: "#423a72",
      faceRoughness: 0.1,
      faceMetalness: 0.22,
      rimColor: "#8ea8cc",
      collarColor: "#d8f0ff",
      rimRoughness: 0.14,
      rimMetalness: 0.94,
      innerRingColor: "#88f2e4",
      emblemColor: "#f6fbff",
      emblemAccent: "#4ee8d4",
      emblemShadow: "rgba(18, 10, 36, 0.80)",
      emblemMetalness: 0.92,
      emblemRoughness: 0.12,
      clearcoat: 1.0,
      clearcoatRoughness: 0.04,
      iridescence: 1.0,
      iridescenceIOR: 1.62,
      iridescenceThicknessRange: [180, 640],
      shader: "dichroic",
    },
  },
  {
    id: "store-dice-aurora-nebula-resin",
    slug: "aurora-nebula-resin",
    name: "Aurora Nebula Resin (Full Set)",
    subtitle:
      "Deep liquid-core resin refracting swirling starlight glitter flakes and aurora ribbons",
    category: "Store",
    price: "$3.49",
    badge: "Store",
    glowHex: "#2cc8ff",
    archetype: "liquid-core",
    atlas: {
      seed: 77,
      surfaceStyle: "glass",
      baseColor: "#8ec8f8",
      baseRoughness: 0.02,
      baseMetalness: 0.0,
      baseTransmission: 1.0,
      inkColor: "#f2f8ff",
      inkOutline: "rgba(8,26,58,0.72)",
      inkRim: "#ffffff",
      inkRoughness: 0.16,
      inkMetalness: 0.9,
      inkTransmission: 0.0,
      face20Emblem: "nebula-sunburst",
      face20Accent: "#ffd872",
      face20Scale: 0.96,
      normalStrength: 4.5,
    },
    material: {
      transmission: 0.95,
      ior: 1.52,
      thickness: 1.15,
      attenuationColorHex: 0x0c3478,
      attenuationDistance: 1.75,
      clearcoat: 1.0,
      clearcoatRoughness: 0.02,
      envMapIntensity: 1.15,
    },
    liquidCore: {
      heartColor: [0.55, 1.55, 1.95],
      pointLightHex: 0x28c8ff,
      pointLightIntensity: 1.5,
    },
    coin: {
      seed: 777,
      headsEmblem: "nebula-sunburst",
      faceColor: "#0a1e4a",
      faceInnerColor: "#144894",
      facePattern: "nebula",
      faceRoughness: 0.12,
      faceMetalness: 0.1,
      rimColor: "#78a6d8",
      collarColor: "#d8eeff",
      rimRoughness: 0.18,
      rimMetalness: 0.95,
      innerRingColor: "#6be4ff",
      emblemColor: "#f2f8ff",
      emblemAccent: "#ffd872",
      emblemShadow: "rgba(4, 12, 30, 0.85)",
      emblemMetalness: 0.92,
      emblemRoughness: 0.16,
      clearcoat: 1.0,
      clearcoatRoughness: 0.04,
      emissiveColor: "#0c2856",
      emissiveIntensity: 0.45,
    },
  },
  {
    id: "store-dice-living-flame-glass",
    slug: "living-flame-glass",
    name: "Living Flame Glass (Full Set)",
    subtitle:
      "Clear smoked glass dice housing an upright flickering 3D elemental flame and embers",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#ff5a14",
    archetype: "living-flame",
    atlas: {
      seed: 66,
      surfaceStyle: "glass",
      baseColor: "#9c8b84",
      baseRoughness: 0.02,
      baseMetalness: 0.0,
      baseTransmission: 1.0,
      inkColor: "#ffd478",
      inkOutline: "rgba(38,10,2,0.82)",
      inkRim: "#ffecb5",
      inkRoughness: 0.18,
      inkMetalness: 0.94,
      inkTransmission: 0.0,
      face20Emblem: "flame-crest",
      face20Accent: "#ff5a14",
      normalStrength: 4.6,
    },
    material: {
      transmission: 0.94,
      ior: 1.48,
      thickness: 0.85,
      attenuationColorHex: 0x6e200a,
      attenuationDistance: 3.1,
      clearcoat: 1.0,
      clearcoatRoughness: 0.02,
      envMapIntensity: 0.58,
    },
    coin: {
      seed: 666,
      headsEmblem: "flame-crest",
      faceColor: "#2a120a",
      faceInnerColor: "#7c260a",
      facePattern: "ember",
      faceRoughness: 0.14,
      faceMetalness: 0.12,
      rimColor: "#c47430",
      collarColor: "#ffb860",
      rimRoughness: 0.22,
      rimMetalness: 0.94,
      innerRingColor: "#ffae46",
      emblemColor: "#ffd878",
      emblemAccent: "#ff5a14",
      emblemShadow: "rgba(24, 6, 2, 0.86)",
      emblemMetalness: 0.9,
      emblemRoughness: 0.18,
      clearcoat: 0.95,
      clearcoatRoughness: 0.05,
      emissiveColor: "#5c1b04",
      emissiveIntensity: 0.55,
    },
  },
  {
    id: "store-dice-hollow-filigree-cage-ruby",
    slug: "hollow-filigree-cage-ruby",
    name: "Hollow Filigree Cage (Full Set)",
    subtitle:
      "Open-frame hollow metal filigree cage enclosing a counter-spinning jewel core",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#e61938",
    archetype: "filigree-cage",
    cage: {
      primaryColorHex: 0xdcb977,
      primaryMetalness: 0.95,
      primaryRoughness: 0.22,
      trimColorHex: 0xd5dbe4,
      trimMetalness: 0.96,
      trimRoughness: 0.18,
      badgeStyle: "filigree",
      face20Emblem: "sovereign-crown",
      face20Accent: "#e61938",
      coreKind: "ruby",
      pointLightHex: 0xe60828,
      pointLightIntensity: 2.0,
    },
    coin: {
      seed: 555,
      headsEmblem: "sovereign-crown",
      faceColor: "#26080f",
      faceInnerColor: "#520a18",
      faceRoughness: 0.24,
      faceMetalness: 0.18,
      rimColor: "#cfa860",
      collarColor: "#f0d490",
      rimRoughness: 0.2,
      rimMetalness: 0.96,
      innerRingColor: "#d6dce6",
      emblemColor: "#f4d68c",
      emblemAccent: "#e61938",
      emblemShadow: "rgba(12, 2, 4, 0.85)",
      emblemMetalness: 0.96,
      emblemRoughness: 0.18,
      clearcoat: 0.82,
      emissiveColor: "#2a040a",
      emissiveIntensity: 0.45,
    },
  },
  {
    id: "store-dice-chrono-astrolabe-cage",
    slug: "chrono-astrolabe-cage",
    name: "Chrono-Astrolabe Cage (Full Set)",
    subtitle:
      "Hollow gunmetal and bronze mechanical cage with 3 counter-rotating gyroscope rings",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#46b8ff",
    archetype: "astrolabe-cage",
    cage: {
      primaryColorHex: 0x3a4352,
      primaryMetalness: 0.92,
      primaryRoughness: 0.26,
      trimColorHex: 0xe0be78,
      trimMetalness: 0.95,
      trimRoughness: 0.2,
      badgeStyle: "astrolabe",
      face20Emblem: "astrolabe-star",
      face20Accent: "#42c8ff",
      coreKind: "sapphire-astrolabe",
      pointLightHex: 0x46b8ff,
      pointLightIntensity: 1.7,
    },
    coin: {
      seed: 888,
      headsEmblem: "astrolabe-star",
      faceColor: "#202734",
      faceInnerColor: "#303a4c",
      faceRoughness: 0.28,
      faceMetalness: 0.68,
      rimColor: "#485468",
      collarColor: "#e6c47c",
      rimRoughness: 0.24,
      rimMetalness: 0.94,
      innerRingColor: "#e0be78",
      emblemColor: "#f0d088",
      emblemAccent: "#42c8ff",
      emblemShadow: "rgba(6, 10, 18, 0.86)",
      emblemMetalness: 0.95,
      emblemRoughness: 0.2,
      clearcoat: 0.42,
    },
  },
];

const SPEC_BY_ID = new Map<string, CosmeticDice3DSpec>(
  ALL_COSMETIC_DICE_3D_SPECS.map((s) => [s.id, s]),
);

const SPEC_BY_SLUG = new Map<string, CosmeticDice3DSpec>(
  ALL_COSMETIC_DICE_3D_SPECS.map((s) => [s.slug, s]),
);

/** Canonical DB UUIDs for the 11 paid Store dice sets (matching 20261205010000 migration). */
export const STORE_DICE_CANONICAL_IDS: Readonly<Record<string, string>> = {
  "store-dice-molten-ember-obsidian": "e0000005-0001-4000-8000-000000000038",
  "store-dice-white-marble": "e0000005-0001-4000-8000-000000000039",
  "store-dice-dark-onyx": "e0000005-0001-4000-8000-000000000040",
  "store-dice-astral-brass-enamel": "e0000005-0001-4000-8000-000000000041",
  "store-dice-labradorite-relic": "e0000005-0001-4000-8000-000000000042",
  "store-dice-opalite-moonstone-store": "e0000005-0001-4000-8000-000000000043",
  "store-dice-dichroic-prism-crystal": "e0000005-0001-4000-8000-000000000044",
  "store-dice-aurora-nebula-resin": "e0000005-0001-4000-8000-000000000045",
  "store-dice-living-flame-glass": "e0000005-0001-4000-8000-000000000046",
  "store-dice-hollow-filigree-cage-ruby":
    "e0000005-0001-4000-8000-000000000047",
  "store-dice-chrono-astrolabe-cage": "e0000005-0001-4000-8000-000000000048",
};

const LEGACY_DICE_ALIASES: Readonly<Record<string, string>> = {
  // Starter DB UUIDs ("Classic Charcoal Full Set" & "Classic Cream Full Set")
  "00000000-0000-4000-8000-000000000003": "default-dice-classic-charcoal",
  "00000000-0000-4000-8000-000000000015": "default-dice-classic-cream",
  // Canonical Patreon Dice DB UUIDs
  "e0000006-0001-4000-8000-000000000003": "patreon-01-initiate-dice",
  "e0000006-0001-4000-8000-000000000007": "patreon-02-adept-dice",
  "e0000006-0001-4000-8000-000000000011": "patreon-03-mage-dice",
  "e0000006-0001-4000-8000-000000000015": "patreon-04-archmage-dice",
  "e0000006-0001-4000-8000-000000000019": "patreon-05-benefactor-dice",
  // Canonical Paid Store Dice DB UUIDs
  ...Object.fromEntries(
    Object.entries(STORE_DICE_CANONICAL_IDS).map(([specId, uuid]) => [
      uuid,
      specId,
    ]),
  ),
  // Legacy TabletopDiceStyle values
  cream: "default-dice-classic-cream",
  charcoal: "default-dice-classic-charcoal",
  "obsidian-ember": "store-dice-molten-ember-obsidian",
  "gold-relic": "patreon-05-benefactor-dice",
  // Short workbench aliases
  "classic-cream": "default-dice-classic-cream",
  "classic-charcoal": "default-dice-classic-charcoal",
  "white-marble": "store-dice-white-marble",
  "dark-onyx": "store-dice-dark-onyx",
  "opalite-moonstone": "store-dice-opalite-moonstone-store",
  "hollow-filigree-cage": "store-dice-hollow-filigree-cage-ruby",
  "patreon-01-initiate": "patreon-01-initiate-dice",
  "patreon-02-adept": "patreon-02-adept-dice",
  "patreon-03-mage": "patreon-03-mage-dice",
  "patreon-04-archmage": "patreon-04-archmage-dice",
  "patreon-05-benefactor": "patreon-05-benefactor-dice",
};

/**
 * Resolve any canonical catalogue ID, short slug, assetRef path, or legacy
 * TabletopDiceStyle alias to one of the 18 real 3D Spellwake dice specs.
 */
export function resolveDice3DSpec(
  idOrAssetRef: string | null | undefined,
): CosmeticDice3DSpec | null {
  if (!idOrAssetRef) return null;
  const trimmed = idOrAssetRef.trim();
  if (!trimmed) return null;

  const direct = SPEC_BY_ID.get(trimmed) ?? SPEC_BY_SLUG.get(trimmed);
  if (direct) return direct;

  const lower = trimmed.toLowerCase();
  const aliased = LEGACY_DICE_ALIASES[lower];
  if (aliased) return SPEC_BY_ID.get(aliased) ?? null;

  for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
    if (
      lower === spec.id ||
      lower === spec.slug ||
      lower.includes(spec.id) ||
      lower.includes(spec.slug)
    ) {
      return spec;
    }
  }
  return null;
}

// =============================================================================
// 2. CANONICAL SPELLWAKE LOGO AND SOBEL NORMAL GENERATOR
// =============================================================================

function drawSpellwakeLogoVector(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  scale: number,
  fill: string | null,
  stroke?: string | null,
  strokeW = 0,
): void {
  const mark = spellwakePaths();
  if (!mark) return;
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.translate(-30, -35);
  const { upper, lower } = mark;
  if (stroke && strokeW > 0) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = strokeW;
    ctx.lineJoin = "round";
    ctx.stroke(upper);
    ctx.stroke(lower);
  }
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill(upper, "evenodd");
    ctx.fill(lower, "evenodd");
  }
  ctx.restore();
}

function hasDomCanvas(): boolean {
  return (
    typeof document !== "undefined" &&
    typeof document.createElement === "function"
  );
}

function heightCanvasToNormalTexture(
  heightCanvas: HTMLCanvasElement,
  strength = 4.2,
): THREE.CanvasTexture {
  const w = heightCanvas.width;
  const h = heightCanvas.height;
  const ctx = heightCanvas.getContext("2d", { willReadFrequently: true })!;
  const src = ctx.getImageData(0, 0, w, h).data;
  const outCanvas = document.createElement("canvas");
  outCanvas.width = w;
  outCanvas.height = h;
  const outCtx = outCanvas.getContext("2d")!;
  const outImg = outCtx.createImageData(w, h);
  const dst = outImg.data;

  const invScale = strength / 255;
  const maxX = w - 1;
  const maxY = h - 1;

  for (let y = 0; y < h; y++) {
    const yUp = (y > 0 ? y - 1 : 0) * w;
    const yMid = y * w;
    const yDn = (y < maxY ? y + 1 : maxY) * w;
    for (let x = 0; x < w; x++) {
      const xL = x > 0 ? x - 1 : 0;
      const xR = x < maxX ? x + 1 : maxX;
      const tl = src[(yUp + xL) << 2]!;
      const tc = src[(yUp + x) << 2]!;
      const tr = src[(yUp + xR) << 2]!;
      const ml = src[(yMid + xL) << 2]!;
      const mr = src[(yMid + xR) << 2]!;
      const bl = src[(yDn + xL) << 2]!;
      const bc = src[(yDn + x) << 2]!;
      const br = src[(yDn + xR) << 2]!;

      const dx = tr + (mr << 1) + br - (tl + (ml << 1) + bl);
      const dy = bl + (bc << 1) + br - (tl + (tc << 1) + tr);

      const nx = -dx * invScale;
      const ny = dy * invScale;
      const invLen = 1 / Math.sqrt(nx * nx + ny * ny + 1);

      const idx = (yMid + x) << 2;
      dst[idx] = (nx * invLen * 0.5 + 0.5) * 255;
      dst[idx + 1] = (ny * invLen * 0.5 + 0.5) * 255;
      dst[idx + 2] = (invLen * 0.5 + 0.5) * 255;
      dst[idx + 3] = 255;
    }
  }
  outCtx.putImageData(outImg, 0, 0);
  const tex = new THREE.CanvasTexture(outCanvas);
  tex.colorSpace = THREE.NoColorSpace;
  tex.anisotropy = 8;
  tex.needsUpdate = true;
  return tex;
}

type CachedTextureEntry<T> = {
  value: T;
  refs: number;
  evicted: boolean;
  idleSinceMs: number;
  disposeValue: () => void;
};

const DICE_CACHE_IDLE_TTL_MS = 30_000;

class RefCountedTextureCache<T> {
  private readonly entries = new Map<string, CachedTextureEntry<T>>();
  private idleTimer: ReturnType<typeof setTimeout> | null = null;
  constructor(private readonly maxEntries: number) {}

  acquire(
    key: string,
    create: () => T,
    disposeValue: (val: T) => void,
  ): { value: T; release: () => void } {
    let entry = this.entries.get(key);
    if (entry) {
      // Refresh LRU order.
      this.entries.delete(key);
      this.entries.set(key, entry);
      entry.refs += 1;
      entry.idleSinceMs = 0;
    } else {
      const value = create();
      entry = {
        value,
        refs: 1,
        evicted: false,
        idleSinceMs: 0,
        disposeValue: () => disposeValue(value),
      };
      this.entries.set(key, entry);
      this.pruneIdle();
    }
    const bound = entry;
    let released = false;
    return {
      value: bound.value,
      release: () => {
        if (released) return;
        released = true;
        bound.refs = Math.max(0, bound.refs - 1);
        if (bound.refs === 0) {
          if (bound.evicted) {
            bound.disposeValue();
          } else {
            bound.idleSinceMs = Date.now();
            this.pruneIdle();
            this.scheduleIdleEviction();
          }
        }
      },
    };
  }

  clear(): void {
    if (this.idleTimer !== null) {
      clearTimeout(this.idleTimer);
      this.idleTimer = null;
    }
    for (const entry of this.entries.values()) {
      if (entry.refs === 0) {
        entry.disposeValue();
      } else {
        entry.evicted = true;
      }
    }
    this.entries.clear();
  }

  private scheduleIdleEviction(): void {
    if (this.idleTimer !== null || typeof setTimeout === "undefined") return;
    this.idleTimer = setTimeout(() => {
      this.idleTimer = null;
      const now = Date.now();
      let hasRemainingIdle = false;
      for (const [k, entry] of this.entries) {
        if (entry.refs !== 0) continue;
        if (now - entry.idleSinceMs >= DICE_CACHE_IDLE_TTL_MS) {
          this.entries.delete(k);
          entry.disposeValue();
        } else {
          hasRemainingIdle = true;
        }
      }
      if (hasRemainingIdle) {
        this.scheduleIdleEviction();
      }
    }, DICE_CACHE_IDLE_TTL_MS);
  }

  private pruneIdle(): void {
    if (this.entries.size <= this.maxEntries) return;
    for (const [k, entry] of this.entries) {
      if (this.entries.size <= this.maxEntries) break;
      if (entry.refs === 0) {
        this.entries.delete(k);
        entry.disposeValue();
      }
    }
  }
}

const reedNormalCache = new RefCountedTextureCache<THREE.CanvasTexture>(1);

function drawD20CrestIcon(
  ctx: CanvasRenderingContext2D,
  emblemType: Dice3DEmblemKind,
  cx: number,
  cy: number,
  opts: {
    fill?: string | null;
    stroke?: string | null;
    strokeW?: number;
    blur?: number;
    scale?: number;
    accentFill?: string | null;
  } = {},
): void {
  const {
    fill = null,
    stroke = null,
    strokeW = 0,
    scale = 1.0,
    accentFill = null,
  } = opts;

  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.lineJoin = "round";
  ctx.lineCap = "round";

  if (emblemType === "spellwake-logo") {
    drawSpellwakeLogoVector(ctx, 0, 0, 1.38, fill, stroke, strokeW);
    ctx.restore();
    return;
  }

  const paintFilled = (customFill: string | null = null): void => {
    if (stroke && strokeW > 0) {
      ctx.strokeStyle = stroke;
      ctx.lineWidth = strokeW;
      ctx.stroke();
    }
    const f = customFill ?? fill;
    if (f) {
      ctx.fillStyle = f;
      ctx.fill();
    }
  };

  const paintStroked = (baseW: number): void => {
    if (stroke && strokeW > 0) {
      ctx.strokeStyle = stroke;
      ctx.lineWidth = baseW + strokeW;
      ctx.stroke();
    }
    if (fill) {
      ctx.strokeStyle = fill;
      ctx.lineWidth = baseW;
      ctx.stroke();
    }
  };

  const drawStar = (
    ox: number,
    oy: number,
    rays: number,
    longR: number,
    shortR: number,
    longW: number,
    shortW: number,
    centerR: number,
  ): void => {
    ctx.save();
    ctx.translate(ox, oy);
    for (let i = 0; i < rays; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI * 2) / rays);
      const isCard = i % 2 === 0;
      const len = isCard ? longR : shortR;
      const wid = isCard ? longW : shortW;
      ctx.beginPath();
      ctx.moveTo(0, -len);
      ctx.lineTo(wid, -wid * 0.48);
      ctx.lineTo(0, 0);
      ctx.lineTo(-wid, -wid * 0.48);
      ctx.closePath();
      paintFilled();
      ctx.restore();
    }
    if (centerR > 0) {
      ctx.beginPath();
      ctx.arc(0, 0, centerR, 0, Math.PI * 2);
      paintFilled();
    }
    ctx.restore();
  };

  if (emblemType === "flame-crest") {
    ctx.save();
    ctx.translate(0, 3);
    ctx.beginPath();
    ctx.moveTo(0, -44);
    ctx.bezierCurveTo(13, -24, 24, -6, 19, 15);
    ctx.bezierCurveTo(15, 28, 7, 35, 0, 38);
    ctx.bezierCurveTo(-7, 35, -15, 28, -19, 15);
    ctx.bezierCurveTo(-24, -6, -13, -24, 0, -44);
    ctx.closePath();
    paintFilled();

    for (const side of [-1, 1]) {
      ctx.save();
      ctx.scale(side, 1);
      ctx.beginPath();
      ctx.moveTo(18, 27);
      ctx.bezierCurveTo(37, 17, 40, -6, 28, -24);
      ctx.bezierCurveTo(29, -8, 24, 4, 17, 10);
      ctx.closePath();
      paintFilled();
      ctx.restore();
    }

    if (accentFill) {
      ctx.beginPath();
      ctx.moveTo(0, -14);
      ctx.bezierCurveTo(8, 2, 9, 16, 0, 27);
      ctx.bezierCurveTo(-9, 16, -8, 2, 0, -14);
      ctx.closePath();
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
    ctx.restore();
  } else if (emblemType === "astral-compass") {
    ctx.beginPath();
    ctx.arc(0, 0, 37, 0, Math.PI * 2);
    paintStroked(4.4);

    for (let i = 0; i < 4; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI) / 2);
      ctx.beginPath();
      ctx.moveTo(0, -42);
      ctx.lineTo(0, -33);
      paintStroked(4.4);
      ctx.restore();
    }
    drawStar(0, 0, 8, 36, 23, 7.6, 4.8, 8.8);
    if (accentFill) {
      ctx.beginPath();
      ctx.arc(0, 0, 4.4, 0, Math.PI * 2);
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
  } else if (emblemType === "relic-star") {
    ctx.beginPath();
    ctx.arc(0, 0, 35, 0, Math.PI * 2);
    paintStroked(3.8);

    for (let i = 0; i < 4; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI) / 2);
      ctx.beginPath();
      ctx.moveTo(0, -41.5);
      ctx.lineTo(5.2, -35);
      ctx.lineTo(0, -28.5);
      ctx.lineTo(-5.2, -35);
      ctx.closePath();
      paintFilled();
      ctx.restore();
    }
    drawStar(0, 0, 8, 31, 20, 7.2, 4.5, 8.2);
    if (accentFill) {
      ctx.beginPath();
      ctx.arc(0, 0, 4.2, 0, Math.PI * 2);
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
  } else if (emblemType === "lunar-crescent") {
    ctx.beginPath();
    ctx.arc(-5, 0, 35, -Math.PI * 0.62, Math.PI * 0.62, true);
    ctx.arc(11, 0, 28, Math.PI * 0.48, -Math.PI * 0.48, false);
    ctx.closePath();
    paintFilled();

    drawStar(15, -2, 8, 19, 10.5, 4.4, 2.7, 4.4);
    drawStar(27, -23, 4, 6.2, 6.2, 2.2, 2.2, 1.8);
  } else if (emblemType === "prism-diamond") {
    drawStar(0, 0, 8, 40, 26, 4.4, 2.8, 6.0);
    ctx.beginPath();
    ctx.moveTo(0, -37);
    ctx.lineTo(25, 0);
    ctx.lineTo(0, 37);
    ctx.lineTo(-25, 0);
    ctx.closePath();
    paintStroked(4.4);

    ctx.beginPath();
    ctx.moveTo(0, -22);
    ctx.lineTo(15, 0);
    ctx.lineTo(0, 22);
    ctx.lineTo(-15, 0);
    ctx.closePath();
    paintFilled();

    if (accentFill) {
      ctx.beginPath();
      ctx.moveTo(0, -10.5);
      ctx.lineTo(7, 0);
      ctx.lineTo(0, 10.5);
      ctx.lineTo(-7, 0);
      ctx.closePath();
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
  } else if (emblemType === "nebula-sunburst") {
    ctx.save();
    ctx.rotate(-0.44);
    ctx.beginPath();
    ctx.ellipse(0, 0, 39, 15.5, 0, 0, Math.PI * 2);
    paintStroked(3.8);
    ctx.rotate(0.88);
    ctx.beginPath();
    ctx.ellipse(0, 0, 39, 15.5, 0, 0, Math.PI * 2);
    paintStroked(3.8);
    ctx.restore();

    drawStar(0, 0, 8, 32, 19, 5.8, 3.4, 8.8);
    if (accentFill) {
      ctx.beginPath();
      ctx.arc(0, 0, 4.5, 0, Math.PI * 2);
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
  } else if (emblemType === "sovereign-crown") {
    ctx.save();
    ctx.translate(0, -10);
    ctx.beginPath();
    ctx.moveTo(-24, 11);
    ctx.lineTo(-30, -12);
    ctx.lineTo(-13, 1);
    ctx.lineTo(0, -21);
    ctx.lineTo(13, 1);
    ctx.lineTo(30, -12);
    ctx.lineTo(24, 11);
    ctx.closePath();
    paintFilled();

    ctx.beginPath();
    ctx.rect(-25, 13, 50, 6.2);
    paintFilled();

    for (const [px, py, pr] of [
      [-30, -15, 3.8],
      [0, -24.5, 4.6],
      [30, -15, 3.8],
    ] as const) {
      ctx.beginPath();
      ctx.arc(px, py, pr, 0, Math.PI * 2);
      paintFilled();
    }
    ctx.restore();

    ctx.save();
    ctx.translate(0, 22);
    ctx.beginPath();
    ctx.moveTo(0, -15);
    ctx.lineTo(12, 0);
    ctx.lineTo(0, 15);
    ctx.lineTo(-12, 0);
    ctx.closePath();
    if (accentFill) {
      ctx.fillStyle = accentFill;
      ctx.fill();
      ctx.strokeStyle = fill ?? "#f7deab";
      ctx.lineWidth = 3.2;
      ctx.stroke();
    } else {
      paintFilled();
    }
    ctx.restore();
  } else if (emblemType === "astrolabe-star") {
    ctx.beginPath();
    ctx.arc(0, 0, 35, 0, Math.PI * 2);
    paintStroked(4.4);

    ctx.beginPath();
    ctx.arc(0, -4, 21, 0, Math.PI * 2);
    paintStroked(2.8);

    ctx.beginPath();
    ctx.moveTo(-34, 0);
    ctx.lineTo(34, 0);
    ctx.moveTo(0, -34);
    ctx.lineTo(0, 34);
    paintStroked(2.8);

    drawStar(0, 0, 8, 25, 15, 5.2, 3.2, 6.6);
    if (accentFill) {
      ctx.beginPath();
      ctx.arc(0, 0, 4.4, 0, Math.PI * 2);
      ctx.fillStyle = accentFill;
      ctx.fill();
    }
  } else {
    drawStar(0, 0, 8, 34, 20, 6.5, 4.0, 8.0);
  }

  ctx.restore();
}

type IcosahedronEdge = {
  u: number;
  v: number;
  faces: number[];
};

type IcosahedronTopology = {
  verts: THREE.Vector3[];
  faces: [number, number, number][];
  faceNumbers: number[];
  edges: IcosahedronEdge[];
};

function getIcosahedronTopology(radius = 1.0): IcosahedronTopology {
  const t = (1 + Math.sqrt(5)) / 2;
  const rawVerts = (
    [
      [-1, t, 0],
      [1, t, 0],
      [-1, -t, 0],
      [1, -t, 0],
      [0, -1, t],
      [0, 1, t],
      [0, -1, -t],
      [0, 1, -t],
      [t, 0, -1],
      [t, 0, 1],
      [-t, 0, -1],
      [-t, 0, 1],
    ] as const
  ).map(([x, y, z]) =>
    new THREE.Vector3(x, y, z).normalize().multiplyScalar(radius),
  );

  const rawFaces: [number, number, number][] = [
    [0, 11, 5],
    [0, 5, 1],
    [0, 1, 7],
    [0, 7, 10],
    [0, 10, 11],
    [1, 5, 9],
    [5, 11, 4],
    [11, 10, 2],
    [10, 7, 6],
    [7, 1, 8],
    [3, 9, 4],
    [3, 4, 2],
    [3, 2, 6],
    [3, 6, 8],
    [3, 8, 9],
    [4, 9, 5],
    [2, 4, 11],
    [6, 2, 10],
    [8, 6, 7],
    [9, 8, 1],
  ];

  const faces: [number, number, number][] = rawFaces.map(([a, b, c]) => {
    const va = rawVerts[a]!;
    const vb = rawVerts[b]!;
    const vc = rawVerts[c]!;
    const n = new THREE.Vector3()
      .subVectors(vb, va)
      .cross(new THREE.Vector3().subVectors(vc, va));
    const center = new THREE.Vector3()
      .add(va)
      .add(vb)
      .add(vc)
      .multiplyScalar(1 / 3);
    return n.dot(center) < 0 ? [a, c, b] : [a, b, c];
  });

  const faceCenters = faces.map(([a, b, c]) =>
    new THREE.Vector3()
      .add(rawVerts[a]!)
      .add(rawVerts[b]!)
      .add(rawVerts[c]!)
      .normalize(),
  );
  const faceNumbers = new Array<number>(20).fill(0);
  const used = new Array<boolean>(20).fill(false);
  const numberOrder = [20, 2, 8, 14, 18, 4, 12, 16, 6, 10];
  let pairIdx = 0;
  for (let i = 0; i < 20; i++) {
    if (used[i]) continue;
    let opp = -1;
    let minDot = 1;
    for (let j = i + 1; j < 20; j++) {
      if (used[j]) continue;
      const d = faceCenters[i]!.dot(faceCenters[j]!);
      if (d < minDot) {
        minDot = d;
        opp = j;
      }
    }
    const hi = numberOrder[pairIdx++]!;
    faceNumbers[i] = hi;
    faceNumbers[opp] = 21 - hi;
    used[i] = true;
    used[opp] = true;
  }

  const edgeMap = new Map<string, IcosahedronEdge>();
  const edges: IcosahedronEdge[] = [];
  faces.forEach((f, fIdx) => {
    for (let k = 0; k < 3; k++) {
      const u = f[k]!;
      const v = f[(k + 1) % 3]!;
      const key = u < v ? `${u}_${v}` : `${v}_${u}`;
      const existing = edgeMap.get(key);
      if (!existing) {
        const edge: IcosahedronEdge = {
          u: Math.min(u, v),
          v: Math.max(u, v),
          faces: [fIdx],
        };
        edgeMap.set(key, edge);
        edges.push(edge);
      } else {
        existing.faces.push(fIdx);
      }
    }
  });

  return { verts: rawVerts, faces, faceNumbers, edges };
}

const unitD20 = getIcosahedronTopology();

function orientD20(
  face: number,
  targetN: THREE.Vector3,
  worldUp: THREE.Vector3,
): THREE.Quaternion {
  const topo = unitD20;
  const fIdx = topo.faceNumbers.indexOf(face);
  if (fIdx < 0) throw new RangeError("Expected a d20 face from 1 to 20");
  const [a, b, c] = topo.faces[fIdx]!;
  const va = topo.verts[a]!;
  const vb = topo.verts[b]!;
  const vc = topo.verts[c]!;
  const center = new THREE.Vector3()
    .add(va)
    .add(vb)
    .add(vc)
    .multiplyScalar(1 / 3);
  const normal = center.clone().normalize();
  const localUp = new THREE.Vector3()
    .subVectors(va, center)
    .projectOnPlane(normal)
    .normalize();
  const localRight = new THREE.Vector3()
    .crossVectors(localUp, normal)
    .normalize();

  const mLocal = new THREE.Matrix4().makeBasis(localRight, localUp, normal);

  const targetR = new THREE.Vector3()
    .crossVectors(worldUp, targetN)
    .normalize();
  const targetU = new THREE.Vector3()
    .crossVectors(targetN, targetR)
    .normalize();
  const mTarget = new THREE.Matrix4().makeBasis(targetR, targetU, targetN);

  const mRot = new THREE.Matrix4().multiplyMatrices(
    mTarget,
    mLocal.clone().transpose(),
  );
  return new THREE.Quaternion().setFromRotationMatrix(mRot);
}

/** Turn the numbered atlas triangle towards +Y with its apex away from the player. */
export function d20Landing(face: number): THREE.Quaternion {
  return orientD20(
    face,
    new THREE.Vector3(0, 1, 0),
    new THREE.Vector3(0, 0, -1),
  );
}

/** Support height of a unit-radius d20 above the tabletop during a tumble. */
export function d20Height(rotation: THREE.Quaternion): number {
  const { x, y, z, w } = rotation;
  const a = 2 * (x * y + w * z);
  const b = 1 - 2 * (x * x + z * z);
  const c = 2 * (y * z - w * x);
  let height = 0;
  for (const v of unitD20.verts)
    height = Math.max(height, -(v.x * a + v.y * b + v.z * c));
  return height;
}

/**
 * Procedural true chamfered/beveled D20 BufferGeometry with 4x5 numeral atlas UVs,
 * 2-strip rounded edge bevels, and 12 fanned vertex corner caps.
 */
export function createBeveledD20Geometry(
  radius = 0.86,
  inset = 0.115,
): THREE.BufferGeometry {
  const topo = getIcosahedronTopology(radius);
  const { verts, faces, faceNumbers, edges } = topo;

  const positions: number[] = [];
  const normals: number[] = [];
  const uvs: number[] = [];

  const pushTri = (
    p0: THREE.Vector3,
    p1: THREE.Vector3,
    p2: THREE.Vector3,
    n0: THREE.Vector3,
    n1: THREE.Vector3,
    n2: THREE.Vector3,
    uv0: [number, number],
    uv1: [number, number],
    uv2: [number, number],
  ): void => {
    positions.push(p0.x, p0.y, p0.z, p1.x, p1.y, p1.z, p2.x, p2.y, p2.z);
    normals.push(n0.x, n0.y, n0.z, n1.x, n1.y, n1.z, n2.x, n2.y, n2.z);
    uvs.push(uv0[0], uv0[1], uv1[0], uv1[1], uv2[0], uv2[1]);
  };

  const blankUV: [number, number] = [0.018, 0.982];

  const faceInsets = faces.map(([a, b, c]) => {
    const va = verts[a]!;
    const vb = verts[b]!;
    const vc = verts[c]!;
    const center = new THREE.Vector3()
      .add(va)
      .add(vb)
      .add(vc)
      .multiplyScalar(1 / 3);
    const normal = new THREE.Vector3()
      .subVectors(vb, va)
      .cross(new THREE.Vector3().subVectors(vc, va))
      .normalize();
    const pa = va.clone().lerp(center, inset);
    const pb = vb.clone().lerp(center, inset);
    const pc = vc.clone().lerp(center, inset);
    return {
      pts: [pa, pb, pc] as [THREE.Vector3, THREE.Vector3, THREE.Vector3],
      map: new Map<number, THREE.Vector3>([
        [a, pa],
        [b, pb],
        [c, pc],
      ]),
      normal,
    };
  });

  const cols = 4;
  const rows = 5;
  faces.forEach((_f, fIdx) => {
    const fi = faceInsets[fIdx]!;
    const num = faceNumbers[fIdx]!;
    const tile = num - 1;
    const col = tile % cols;
    const row = Math.floor(tile / cols);

    const u0 = col / cols;
    const vTop = 1 - row / rows;
    const cw = 1 / cols;
    const ch = 1 / rows;

    const uvA: [number, number] = [u0 + cw * 0.5, vTop - ch * 0.14];
    const uvB: [number, number] = [u0 + cw * 0.14, vTop - ch * 0.8];
    const uvC: [number, number] = [u0 + cw * 0.86, vTop - ch * 0.8];

    pushTri(
      fi.pts[0],
      fi.pts[1],
      fi.pts[2],
      fi.normal,
      fi.normal,
      fi.normal,
      uvA,
      uvB,
      uvC,
    );
  });

  for (const e of edges) {
    const fA = faceInsets[e.faces[0]!]!;
    const fB = faceInsets[e.faces[1]!]!;
    const pAu = fA.map.get(e.u)!;
    const pAv = fA.map.get(e.v)!;
    const pBu = fB.map.get(e.u)!;
    const pBv = fB.map.get(e.v)!;

    const avgN = new THREE.Vector3()
      .addVectors(fA.normal, fB.normal)
      .normalize();
    const bevelLift = radius * inset * 0.095;
    const mU = pAu
      .clone()
      .add(pBu)
      .multiplyScalar(0.5)
      .addScaledVector(avgN, bevelLift);
    const mV = pAv
      .clone()
      .add(pBv)
      .multiplyScalar(0.5)
      .addScaledVector(avgN, bevelLift);

    const pushOrientedQuad = (
      q0: THREE.Vector3,
      q1: THREE.Vector3,
      q2: THREE.Vector3,
      q3: THREE.Vector3,
      n0: THREE.Vector3,
      n1: THREE.Vector3,
      n2: THREE.Vector3,
      n3: THREE.Vector3,
    ): void => {
      const testN = new THREE.Vector3()
        .subVectors(q1, q0)
        .cross(new THREE.Vector3().subVectors(q2, q0));
      if (testN.dot(avgN) >= 0) {
        pushTri(q0, q1, q2, n0, n1, n2, blankUV, blankUV, blankUV);
        pushTri(q0, q2, q3, n0, n2, n3, blankUV, blankUV, blankUV);
      } else {
        pushTri(q0, q2, q1, n0, n2, n1, blankUV, blankUV, blankUV);
        pushTri(q0, q3, q2, n0, n3, n2, blankUV, blankUV, blankUV);
      }
    };

    pushOrientedQuad(pAu, pAv, mV, mU, fA.normal, fA.normal, avgN, avgN);
    pushOrientedQuad(mU, mV, pBv, pBu, avgN, avgN, fB.normal, fB.normal);
  }

  for (let vIdx = 0; vIdx < verts.length; vIdx++) {
    const vPos = verts[vIdx]!;
    const vDir = vPos.clone().normalize();
    const ref =
      Math.abs(vDir.y) < 0.9
        ? new THREE.Vector3(0, 1, 0)
        : new THREE.Vector3(1, 0, 0);
    const tX = new THREE.Vector3().crossVectors(ref, vDir).normalize();
    const tY = new THREE.Vector3().crossVectors(vDir, tX).normalize();

    const corners: { p: THREE.Vector3; n: THREE.Vector3; ang: number }[] = [];
    faceInsets.forEach((fi) => {
      const p = fi.map.get(vIdx);
      if (p) {
        const rel = new THREE.Vector3().subVectors(p, vPos);
        const ang = Math.atan2(rel.dot(tY), rel.dot(tX));
        corners.push({ p, n: fi.normal, ang });
      }
    });
    corners.sort((a, b) => a.ang - b.ang);

    const capCenter = new THREE.Vector3();
    corners.forEach((c) => capCenter.add(c.p));
    capCenter.multiplyScalar(1 / corners.length);
    capCenter.addScaledVector(vDir, radius * inset * 0.145);

    for (let k = 0; k < corners.length; k++) {
      const c0 = corners[k]!;
      const c1 = corners[(k + 1) % corners.length]!;
      const midN = new THREE.Vector3().addVectors(c0.n, c1.n).normalize();
      const midP = c0.p
        .clone()
        .add(c1.p)
        .multiplyScalar(0.5)
        .addScaledVector(midN, radius * inset * 0.095);

      const pushCapTri = (
        a: THREE.Vector3,
        b: THREE.Vector3,
        c: THREE.Vector3,
        na: THREE.Vector3,
        nb: THREE.Vector3,
        nc: THREE.Vector3,
      ): void => {
        const tn = new THREE.Vector3()
          .subVectors(b, a)
          .cross(new THREE.Vector3().subVectors(c, a));
        if (tn.dot(vDir) >= 0) {
          pushTri(a, b, c, na, nb, nc, blankUV, blankUV, blankUV);
        } else {
          pushTri(a, c, b, na, nc, nb, blankUV, blankUV, blankUV);
        }
      };
      pushCapTri(capCenter, c0.p, midP, vDir, c0.n, midN);
      pushCapTri(capCenter, midP, c1.p, vDir, midN, c1.n);
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  return geo;
}

/**
 * Procedural true chamfered/beveled D6 BufferGeometry with 3x2 pip atlas UVs.
 */
export function createBeveledD6Geometry(
  halfSize = 0.4,
  inset = 0.145,
): THREE.BufferGeometry {
  const s = halfSize;
  const verts = [
    new THREE.Vector3(-s, -s, s),
    new THREE.Vector3(s, -s, s),
    new THREE.Vector3(s, s, s),
    new THREE.Vector3(-s, s, s),
    new THREE.Vector3(-s, -s, -s),
    new THREE.Vector3(s, -s, -s),
    new THREE.Vector3(s, s, -s),
    new THREE.Vector3(-s, s, -s),
  ];

  const faceDefs = [
    { idx: [0, 1, 2, 3] as const, num: 6, n: new THREE.Vector3(0, 0, 1) },
    { idx: [5, 4, 7, 6] as const, num: 1, n: new THREE.Vector3(0, 0, -1) },
    { idx: [3, 2, 6, 7] as const, num: 5, n: new THREE.Vector3(0, 1, 0) },
    { idx: [4, 5, 1, 0] as const, num: 2, n: new THREE.Vector3(0, -1, 0) },
    { idx: [1, 5, 6, 2] as const, num: 4, n: new THREE.Vector3(1, 0, 0) },
    { idx: [4, 0, 3, 7] as const, num: 3, n: new THREE.Vector3(-1, 0, 0) },
  ];

  const positions: number[] = [];
  const normals: number[] = [];
  const uvs: number[] = [];
  const blankUV: [number, number] = [0.02, 0.98];

  const pushTri = (
    p0: THREE.Vector3,
    p1: THREE.Vector3,
    p2: THREE.Vector3,
    n0: THREE.Vector3,
    n1: THREE.Vector3,
    n2: THREE.Vector3,
    uv0: [number, number],
    uv1: [number, number],
    uv2: [number, number],
  ): void => {
    positions.push(p0.x, p0.y, p0.z, p1.x, p1.y, p1.z, p2.x, p2.y, p2.z);
    normals.push(n0.x, n0.y, n0.z, n1.x, n1.y, n1.z, n2.x, n2.y, n2.z);
    uvs.push(uv0[0], uv0[1], uv1[0], uv1[1], uv2[0], uv2[1]);
  };

  const faceInsets = faceDefs.map((fd) => {
    const c = new THREE.Vector3();
    fd.idx.forEach((i) => c.add(verts[i]!));
    c.multiplyScalar(0.25);
    const pts = fd.idx.map((i) => verts[i]!.clone().lerp(c, inset));
    const map = new Map<number, THREE.Vector3>();
    fd.idx.forEach((i, k) => map.set(i, pts[k]!));
    return { ...fd, pts, map };
  });

  const cols = 3;
  const rows = 2;
  faceInsets.forEach((fi) => {
    const tile = fi.num - 1;
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    const u0 = col / cols;
    const u1 = (col + 1) / cols;
    const v1 = 1 - row / rows;
    const v0 = 1 - (row + 1) / rows;
    const pad = 0.025;
    const a: [number, number] = [u0 + pad / cols, v0 + pad / rows];
    const b: [number, number] = [u1 - pad / cols, v0 + pad / rows];
    const c: [number, number] = [u1 - pad / cols, v1 - pad / rows];
    const d: [number, number] = [u0 + pad / cols, v1 - pad / rows];
    pushTri(fi.pts[0]!, fi.pts[1]!, fi.pts[2]!, fi.n, fi.n, fi.n, a, b, c);
    pushTri(fi.pts[0]!, fi.pts[2]!, fi.pts[3]!, fi.n, fi.n, fi.n, a, c, d);
  });

  const edgeMap = new Map<string, IcosahedronEdge>();
  faceInsets.forEach((fi, fIdx) => {
    for (let k = 0; k < 4; k++) {
      const u = fi.idx[k]!;
      const v = fi.idx[(k + 1) % 4]!;
      const key = u < v ? `${u}_${v}` : `${v}_${u}`;
      const existing = edgeMap.get(key);
      if (!existing) {
        edgeMap.set(key, {
          u: Math.min(u, v),
          v: Math.max(u, v),
          faces: [fIdx],
        });
      } else {
        existing.faces.push(fIdx);
      }
    }
  });

  const bevelLift = halfSize * inset * 0.22;
  for (const e of edgeMap.values()) {
    const fA = faceInsets[e.faces[0]!]!;
    const fB = faceInsets[e.faces[1]!]!;
    const pAu = fA.map.get(e.u)!;
    const pAv = fA.map.get(e.v)!;
    const pBu = fB.map.get(e.u)!;
    const pBv = fB.map.get(e.v)!;
    const avgN = new THREE.Vector3().addVectors(fA.n, fB.n).normalize();
    const mU = pAu
      .clone()
      .add(pBu)
      .multiplyScalar(0.5)
      .addScaledVector(avgN, bevelLift);
    const mV = pAv
      .clone()
      .add(pBv)
      .multiplyScalar(0.5)
      .addScaledVector(avgN, bevelLift);

    const pushQ = (
      q0: THREE.Vector3,
      q1: THREE.Vector3,
      q2: THREE.Vector3,
      q3: THREE.Vector3,
      n0: THREE.Vector3,
      n1: THREE.Vector3,
      n2: THREE.Vector3,
      n3: THREE.Vector3,
    ): void => {
      const tn = new THREE.Vector3()
        .subVectors(q1, q0)
        .cross(new THREE.Vector3().subVectors(q2, q0));
      if (tn.dot(avgN) >= 0) {
        pushTri(q0, q1, q2, n0, n1, n2, blankUV, blankUV, blankUV);
        pushTri(q0, q2, q3, n0, n2, n3, blankUV, blankUV, blankUV);
      } else {
        pushTri(q0, q2, q1, n0, n2, n1, blankUV, blankUV, blankUV);
        pushTri(q0, q3, q2, n0, n3, n2, blankUV, blankUV, blankUV);
      }
    };
    pushQ(pAu, pAv, mV, mU, fA.n, fA.n, avgN, avgN);
    pushQ(mU, mV, pBv, pBu, avgN, avgN, fB.n, fB.n);
  }

  for (let vIdx = 0; vIdx < 8; vIdx++) {
    const vPos = verts[vIdx]!;
    const vDir = vPos.clone().normalize();
    const ref = new THREE.Vector3(0, 1, 0);
    const tX = new THREE.Vector3().crossVectors(ref, vDir).normalize();
    const tY = new THREE.Vector3().crossVectors(vDir, tX).normalize();
    const cs: { p: THREE.Vector3; n: THREE.Vector3; ang: number }[] = [];
    faceInsets.forEach((fi) => {
      const p = fi.map.get(vIdx);
      if (p) {
        const rel = new THREE.Vector3().subVectors(p, vPos);
        cs.push({ p, n: fi.n, ang: Math.atan2(rel.dot(tY), rel.dot(tX)) });
      }
    });
    cs.sort((a, b) => a.ang - b.ang);
    const cap = new THREE.Vector3();
    cs.forEach((c) => cap.add(c.p));
    cap.multiplyScalar(1 / 3).addScaledVector(vDir, halfSize * inset * 0.34);

    for (let k = 0; k < 3; k++) {
      const c0 = cs[k]!;
      const c1 = cs[(k + 1) % 3]!;
      const midN = new THREE.Vector3().addVectors(c0.n, c1.n).normalize();
      const midP = c0.p
        .clone()
        .add(c1.p)
        .multiplyScalar(0.5)
        .addScaledVector(midN, bevelLift);
      const pushC = (
        a: THREE.Vector3,
        b: THREE.Vector3,
        c: THREE.Vector3,
        na: THREE.Vector3,
        nb: THREE.Vector3,
        nc: THREE.Vector3,
      ): void => {
        const tn = new THREE.Vector3()
          .subVectors(b, a)
          .cross(new THREE.Vector3().subVectors(c, a));
        if (tn.dot(vDir) >= 0) {
          pushTri(a, b, c, na, nb, nc, blankUV, blankUV, blankUV);
        } else {
          pushTri(a, c, b, na, nc, nb, blankUV, blankUV, blankUV);
        }
      };
      pushC(cap, c0.p, midP, vDir, c0.n, midN);
      pushC(cap, midP, c1.p, vDir, midN, c1.n);
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  return geo;
}

/**
 * Double-sided milled D2 Coin geometry with upright non-mirrored planar UVs on both
 * Heads (+Y) and Tails (-Y) faces.
 */
export function createDoubleSidedCoinGeometry(
  coinR = 0.42,
  coinThick = 0.092,
  radialSegs = 64,
): THREE.BufferGeometry {
  const geo = new THREE.CylinderGeometry(
    coinR,
    coinR,
    coinThick,
    radialSegs,
    1,
    false,
  );
  const pos = geo.getAttribute("position") as THREE.BufferAttribute;
  const uv = geo.getAttribute("uv") as THREE.BufferAttribute;
  const index = geo.getIndex();

  for (const grp of geo.groups) {
    if (grp.materialIndex !== 1 && grp.materialIndex !== 2) continue;
    const isTop = grp.materialIndex === 1;
    const visited = new Set<number>();
    for (let k = grp.start; k < grp.start + grp.count; k++) {
      const vi = index ? index.getX(k) : k;
      if (visited.has(vi)) continue;
      visited.add(vi);
      const px = pos.getX(vi);
      const pz = pos.getZ(vi);
      const u = isTop ? 0.5 + 0.5 * (px / coinR) : 0.5 - 0.5 * (px / coinR);
      const v = 0.5 - 0.5 * (pz / coinR);
      uv.setXY(vi, u, v);
    }
  }
  uv.needsUpdate = true;
  return geo;
}

type ResourceTracker = {
  geos: THREE.BufferGeometry[];
  mats: THREE.Material[];
  texs: THREE.Texture[];
  geo<T extends THREE.BufferGeometry>(g: T): T;
  mat<T extends THREE.Material>(m: T): T;
  tex<T extends THREE.Texture>(t: T): T;
  onDispose(fn: () => void): void;
  disposeAll(): void;
};

function createResourceTracker(): ResourceTracker {
  const geos: THREE.BufferGeometry[] = [];
  const mats: THREE.Material[] = [];
  const texs: THREE.Texture[] = [];
  const cleanups: Array<() => void> = [];
  return {
    geos,
    mats,
    texs,
    geo<T extends THREE.BufferGeometry>(g: T): T {
      geos.push(g);
      return g;
    },
    mat<T extends THREE.Material>(m: T): T {
      mats.push(m);
      return m;
    },
    tex<T extends THREE.Texture>(t: T): T {
      texs.push(t);
      return t;
    },
    onDispose(fn: () => void): void {
      cleanups.push(fn);
    },
    disposeAll(): void {
      for (const fn of cleanups) fn();
      for (const t of texs) t.dispose();
      for (const g of geos) g.dispose();
      for (const m of mats) m.dispose();
      cleanups.length = 0;
      texs.length = 0;
      geos.length = 0;
      mats.length = 0;
    },
  };
}

function createReedNormalTexture(
  track: ResourceTracker,
): THREE.CanvasTexture | null {
  if (!hasDomCanvas()) return null;
  const acquired = reedNormalCache.acquire(
    "reed-v1",
    () => {
      const reedC = document.createElement("canvas");
      reedC.width = 512;
      reedC.height = 64;
      const rCtx = reedC.getContext("2d", { willReadFrequently: true })!;
      const grooves = 112;
      for (let x = 0; x < 512; x++) {
        const v = Math.round(
          128 + 110 * Math.sin((x / 512) * grooves * Math.PI * 2),
        );
        rCtx.fillStyle = `rgb(${v},${v},${v})`;
        rCtx.fillRect(x, 0, 1, 64);
      }
      const norm = heightCanvasToNormalTexture(reedC, 3.2);
      norm.wrapS = THREE.RepeatWrapping;
      norm.wrapT = THREE.RepeatWrapping;
      return norm;
    },
    (tex) => tex.dispose(),
  );
  track.onDispose(acquired.release);
  return acquired.value;
}

function buildThemedD2Coin(
  coinCfg: DiceCoinConfig,
  coinR: number,
  buildFaceMat: (heads: boolean) => THREE.MeshPhysicalMaterial,
  track: ResourceTracker,
): THREE.Group {
  const group = new THREE.Group();
  const flipPivot = new THREE.Group();
  group.add(flipPivot);

  const coinThick = coinR * (0.092 / 0.42);
  const reedNormal = createReedNormalTexture(track);

  const rimMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: coinCfg.rimColor,
      roughness: coinCfg.rimRoughness ?? 0.26,
      metalness: coinCfg.rimMetalness ?? 0.92,
      ...(reedNormal
        ? { normalMap: reedNormal, normalScale: new THREE.Vector2(1.0, 0.28) }
        : {}),
    }),
  );

  const collarMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: coinCfg.collarColor,
      roughness: Math.max(0.16, (coinCfg.rimRoughness ?? 0.26) - 0.06),
      metalness: coinCfg.rimMetalness ?? 0.94,
    }),
  );

  const headsMat = buildFaceMat(true);
  const tailsMat = buildFaceMat(false);
  const coinGeo = track.geo(
    createDoubleSidedCoinGeometry(coinR, coinThick, 64),
  );
  const coinMesh = new THREE.Mesh(coinGeo, [rimMat, headsMat, tailsMat]);
  coinMesh.castShadow = true;
  coinMesh.receiveShadow = true;
  flipPivot.add(coinMesh);

  const collarGeo = track.geo(
    new THREE.TorusGeometry(
      coinR - 0.012 * (coinR / 0.42),
      0.018 * (coinR / 0.42),
      12,
      64,
    ),
  );
  for (const sy of [-1, 1]) {
    const ring = new THREE.Mesh(collarGeo, collarMat);
    ring.rotation.x = Math.PI / 2;
    ring.position.y = sy * (coinThick * 0.46);
    flipPivot.add(ring);
  }

  group.userData.flipPivot = flipPivot;
  return group;
}

type PolyhedronTopology = {
  verts: THREE.Vector3[];
  faces: number[][];
  faceNumbers: number[];
};

function orientFacesOutward(
  verts: THREE.Vector3[],
  rawFaces: number[][],
): number[][] {
  return rawFaces.map((face) => {
    const center = new THREE.Vector3();
    for (const idx of face) center.add(verts[idx]!);
    center.multiplyScalar(1 / face.length);
    const e1 = new THREE.Vector3().subVectors(
      verts[face[1]!]!,
      verts[face[0]!]!,
    );
    const e2 = new THREE.Vector3().subVectors(
      verts[face[2]!]!,
      verts[face[0]!]!,
    );
    const normal = new THREE.Vector3().crossVectors(e1, e2);
    // Keep face[0] fixed as the canonical "up" apex (e.g. kite pole on d10)
    // while reversing the remaining vertices when flipping winding.
    return normal.dot(center) < 0
      ? [face[0]!, ...face.slice(1).reverse()]
      : [...face];
  });
}

function getD4Topology(radius = 0.44): PolyhedronTopology {
  const s = radius / Math.sqrt(3);
  const verts = [
    new THREE.Vector3(s, s, s),
    new THREE.Vector3(s, -s, -s),
    new THREE.Vector3(-s, s, -s),
    new THREE.Vector3(-s, -s, s),
  ];
  const faces = orientFacesOutward(verts, [
    [0, 1, 2],
    [0, 3, 1],
    [0, 2, 3],
    [1, 3, 2],
  ]);
  return { verts, faces, faceNumbers: [1, 2, 3, 4] };
}

function getD8Topology(radius = 0.48): PolyhedronTopology {
  const verts = [
    new THREE.Vector3(0, radius, 0),
    new THREE.Vector3(radius, 0, 0),
    new THREE.Vector3(0, 0, radius),
    new THREE.Vector3(-radius, 0, 0),
    new THREE.Vector3(0, 0, -radius),
    new THREE.Vector3(0, -radius, 0),
  ];
  const faces = orientFacesOutward(verts, [
    [0, 2, 1],
    [0, 1, 4],
    [0, 4, 3],
    [0, 3, 2],
    [5, 1, 2],
    [5, 4, 1],
    [5, 3, 4],
    [5, 2, 3],
  ]);
  return { verts, faces, faceNumbers: [1, 3, 5, 7, 8, 6, 4, 2] };
}

function getD10Topology(radius = 0.48): PolyhedronTopology {
  const eqR = radius * 0.94;
  // Coplanar kite faces at the two alternating equatorial latitudes.
  const eqY = radius * Math.tan(Math.PI / 10) ** 2;
  const verts: THREE.Vector3[] = [
    new THREE.Vector3(0, radius, 0),
    new THREE.Vector3(0, -radius, 0),
  ];
  for (let k = 0; k < 5; k++) {
    const a = (k / 5) * Math.PI * 2;
    verts.push(new THREE.Vector3(Math.cos(a) * eqR, eqY, Math.sin(a) * eqR));
  }
  for (let k = 0; k < 5; k++) {
    const a = ((k + 0.5) / 5) * Math.PI * 2;
    verts.push(new THREE.Vector3(Math.cos(a) * eqR, -eqY, Math.sin(a) * eqR));
  }
  const rawFaces: number[][] = [];
  for (let k = 0; k < 5; k++) {
    const u0 = 2 + k;
    const u1 = 2 + ((k + 1) % 5);
    const l0 = 7 + k;
    const l1 = 7 + ((k + 1) % 5);
    rawFaces.push([0, u1, l0, u0]);
    rawFaces.push([1, l0, u1, l1]);
  }
  const faces = orientFacesOutward(verts, rawFaces);
  return { verts, faces, faceNumbers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] };
}

function getD12Topology(radius = 0.5): PolyhedronTopology {
  const ico = getIcosahedronTopology(1.0);
  const verts = ico.faces.map(([a, b, c]) =>
    new THREE.Vector3()
      .add(ico.verts[a]!)
      .add(ico.verts[b]!)
      .add(ico.verts[c]!)
      .normalize()
      .multiplyScalar(radius),
  );
  const rawFaces: number[][] = [];
  for (let vIdx = 0; vIdx < ico.verts.length; vIdx++) {
    const axis = ico.verts[vIdx]!.clone().normalize();
    const incident: number[] = [];
    for (let fIdx = 0; fIdx < ico.faces.length; fIdx++) {
      const f = ico.faces[fIdx]!;
      if (f[0] === vIdx || f[1] === vIdx || f[2] === vIdx) incident.push(fIdx);
    }
    const ref = verts[incident[0]!]!.clone()
      .sub(axis.clone().multiplyScalar(verts[incident[0]!]!.dot(axis)))
      .normalize();
    const ortho = new THREE.Vector3().crossVectors(axis, ref).normalize();
    incident.sort((a, b) => {
      const va = verts[a]!;
      const vb = verts[b]!;
      return (
        Math.atan2(va.dot(ortho), va.dot(ref)) -
        Math.atan2(vb.dot(ortho), vb.dot(ref))
      );
    });
    rawFaces.push(incident);
  }
  const faces = orientFacesOutward(verts, rawFaces);
  return {
    verts,
    faces,
    faceNumbers: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
  };
}

function createBeveledPolyhedronGeometry(
  topo: PolyhedronTopology,
  inset = 0.13,
): THREE.BufferGeometry {
  const { verts, faces, faceNumbers } = topo;
  const positions: number[] = [];
  const normals: number[] = [];
  const uvs: number[] = [];
  const blankUV: [number, number] = [0.018, 0.982];

  const pushTri = (
    p0: THREE.Vector3,
    p1: THREE.Vector3,
    p2: THREE.Vector3,
    n0: THREE.Vector3,
    n1: THREE.Vector3,
    n2: THREE.Vector3,
    uv0: [number, number],
    uv1: [number, number],
    uv2: [number, number],
  ): void => {
    positions.push(p0.x, p0.y, p0.z, p1.x, p1.y, p1.z, p2.x, p2.y, p2.z);
    normals.push(n0.x, n0.y, n0.z, n1.x, n1.y, n1.z, n2.x, n2.y, n2.z);
    uvs.push(uv0[0], uv0[1], uv1[0], uv1[1], uv2[0], uv2[1]);
  };

  const faceInsets = faces.map((face) => {
    const center = new THREE.Vector3();
    for (const idx of face) center.add(verts[idx]!);
    center.multiplyScalar(1 / face.length);
    const e1 = new THREE.Vector3().subVectors(
      verts[face[1]!]!,
      verts[face[0]!]!,
    );
    const e2 = new THREE.Vector3().subVectors(
      verts[face[2]!]!,
      verts[face[0]!]!,
    );
    const normal = new THREE.Vector3().crossVectors(e1, e2).normalize();
    const map = new Map<number, THREE.Vector3>();
    const pts = face.map((idx) => {
      const p = verts[idx]!.clone().lerp(center, inset);
      map.set(idx, p);
      return p;
    });
    return { face, pts, map, center, normal };
  });

  const cols = 4;
  const rows = 5;
  const cw = 1 / cols;
  const ch = 1 / rows;

  faceInsets.forEach((fi, fIdx) => {
    const num = faceNumbers[fIdx] ?? (fIdx % 20) + 1;
    const tile = Math.max(0, Math.min(19, num - 1));
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    const u0 = col / cols;
    const vTop = 1 - row / rows;

    const up = new THREE.Vector3()
      .subVectors(fi.pts[0]!, fi.center)
      .normalize();
    const right = new THREE.Vector3().crossVectors(up, fi.normal).normalize();
    let maxExtent = 0.001;
    for (const p of fi.pts) {
      const d = p.distanceTo(fi.center);
      if (d > maxExtent) maxExtent = d;
    }
    const faceUvs: [number, number][] = fi.pts.map((p) => {
      const rel = new THREE.Vector3().subVectors(p, fi.center);
      const x = rel.dot(right) / maxExtent;
      const y = rel.dot(up) / maxExtent;
      return [u0 + cw * (0.5 + x * 0.36), vTop - ch * (0.55 - y * 0.36)];
    });

    for (let i = 1; i < fi.pts.length - 1; i++) {
      pushTri(
        fi.pts[0]!,
        fi.pts[i]!,
        fi.pts[i + 1]!,
        fi.normal,
        fi.normal,
        fi.normal,
        faceUvs[0]!,
        faceUvs[i]!,
        faceUvs[i + 1]!,
      );
    }
  });

  // Edge bevels between adjacent faces
  const edgeMap = new Map<string, { a: number; b: number; faces: number[] }>();
  faces.forEach((face, fIdx) => {
    for (let i = 0; i < face.length; i++) {
      const u = face[i]!;
      const v = face[(i + 1) % face.length]!;
      const lo = Math.min(u, v);
      const hi = Math.max(u, v);
      const key = `${lo}:${hi}`;
      let entry = edgeMap.get(key);
      if (!entry) {
        entry = { a: lo, b: hi, faces: [] };
        edgeMap.set(key, entry);
      }
      entry.faces.push(fIdx);
    }
  });

  for (const e of edgeMap.values()) {
    if (e.faces.length !== 2) continue;
    const f0 = faceInsets[e.faces[0]!]!;
    const f1 = faceInsets[e.faces[1]!]!;
    const p0a = f0.map.get(e.a)!;
    const p0b = f0.map.get(e.b)!;
    const p1a = f1.map.get(e.a)!;
    const p1b = f1.map.get(e.b)!;
    const edgeMid = new THREE.Vector3()
      .add(p0a)
      .add(p0b)
      .add(p1a)
      .add(p1b)
      .multiplyScalar(0.25);
    const nEdge = new THREE.Vector3()
      .addVectors(f0.normal, f1.normal)
      .normalize();
    const triN = new THREE.Vector3()
      .subVectors(p0b, p0a)
      .cross(new THREE.Vector3().subVectors(p1b, p0a));
    if (triN.dot(edgeMid) >= 0) {
      pushTri(
        p0a,
        p0b,
        p1b,
        f0.normal,
        f0.normal,
        f1.normal,
        blankUV,
        blankUV,
        blankUV,
      );
      pushTri(
        p0a,
        p1b,
        p1a,
        f0.normal,
        f1.normal,
        f1.normal,
        blankUV,
        blankUV,
        blankUV,
      );
    } else {
      pushTri(
        p0a,
        p1b,
        p0b,
        f0.normal,
        f1.normal,
        f0.normal,
        blankUV,
        blankUV,
        blankUV,
      );
      pushTri(
        p0a,
        p1a,
        p1b,
        f0.normal,
        f1.normal,
        f1.normal,
        blankUV,
        blankUV,
        blankUV,
      );
    }
    void nEdge;
  }

  // Vertex corner caps
  for (let vIdx = 0; vIdx < verts.length; vIdx++) {
    const vPos = verts[vIdx]!;
    const vNorm = vPos.clone().normalize();
    const cornerPts: { pt: THREE.Vector3; n: THREE.Vector3 }[] = [];
    for (const fi of faceInsets) {
      const pt = fi.map.get(vIdx);
      if (pt) cornerPts.push({ pt, n: fi.normal });
    }
    if (cornerPts.length < 3) continue;
    const ref = cornerPts[0]!.pt
      .clone()
      .sub(vPos)
      .projectOnPlane(vNorm)
      .normalize();
    const ortho = new THREE.Vector3().crossVectors(vNorm, ref).normalize();
    cornerPts.sort((a, b) => {
      const da = a.pt.clone().sub(vPos);
      const db = b.pt.clone().sub(vPos);
      return (
        Math.atan2(da.dot(ortho), da.dot(ref)) -
        Math.atan2(db.dot(ortho), db.dot(ref))
      );
    });
    const capCenter = new THREE.Vector3();
    for (const c of cornerPts) capCenter.add(c.pt);
    capCenter.multiplyScalar(1 / cornerPts.length);
    for (let i = 0; i < cornerPts.length; i++) {
      const c0 = cornerPts[i]!;
      const c1 = cornerPts[(i + 1) % cornerPts.length]!;
      pushTri(
        capCenter,
        c0.pt,
        c1.pt,
        vNorm,
        c0.n,
        c1.n,
        blankUV,
        blankUV,
        blankUV,
      );
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  return geo;
}

function parseBorderPatinaColor(css: string): {
  color: THREE.Color;
  opacity: number;
} {
  const m = css.match(
    /rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/i,
  );
  if (m) {
    const r = Math.min(255, Math.max(0, Number(m[1]))) / 255;
    const g = Math.min(255, Math.max(0, Number(m[2]))) / 255;
    const b = Math.min(255, Math.max(0, Number(m[3]))) / 255;
    const a = m[4] !== undefined ? Math.min(1, Math.max(0, Number(m[4]))) : 1;
    return {
      color: new THREE.Color().setRGB(r, g, b, THREE.SRGBColorSpace),
      opacity: a,
    };
  }
  return { color: new THREE.Color(css), opacity: 0.35 };
}

/**
 * Builds a shape-exact inset border ribbon on every polygon face of a beveled
 * polyhedron (triangle on d20/d8/d4, pentagon on d12, kite on d10) so every die
 * carries a crisp, aligned outline matching its true face geometry.
 */
function createFaceBorderPatinaGeometry(
  verts: readonly THREE.Vector3[],
  faces: readonly (readonly number[])[],
  faceInset: number,
  outerFrac = 0.085,
  innerFrac = 0.132,
  lift = 0.0014,
): THREE.BufferGeometry {
  const positions: number[] = [];
  const normals: number[] = [];

  for (const face of faces) {
    if (face.length < 3) continue;
    const center = new THREE.Vector3();
    for (const idx of face) center.add(verts[idx]!);
    center.multiplyScalar(1 / face.length);

    const e1 = new THREE.Vector3().subVectors(
      verts[face[1]!]!,
      verts[face[0]!]!,
    );
    const e2 = new THREE.Vector3().subVectors(
      verts[face[2]!]!,
      verts[face[0]!]!,
    );
    const normal = new THREE.Vector3().crossVectors(e1, e2).normalize();
    if (normal.dot(center) < 0) normal.negate();

    const insetPts = face.map((idx) =>
      verts[idx]!.clone().lerp(center, faceInset),
    );
    const outerPts = insetPts.map((p) =>
      p.clone().lerp(center, outerFrac).addScaledVector(normal, lift),
    );
    const innerPts = insetPts.map((p) =>
      p.clone().lerp(center, innerFrac).addScaledVector(normal, lift),
    );

    const n = face.length;
    for (let i = 0; i < n; i++) {
      const j = (i + 1) % n;
      const o0 = outerPts[i]!;
      const o1 = outerPts[j]!;
      const i0 = innerPts[i]!;
      const i1 = innerPts[j]!;
      // Ensure outward winding matching face normal
      const triN = new THREE.Vector3()
        .subVectors(o1, o0)
        .cross(new THREE.Vector3().subVectors(i1, o0));
      if (triN.dot(normal) >= 0) {
        positions.push(
          o0.x,
          o0.y,
          o0.z,
          o1.x,
          o1.y,
          o1.z,
          i1.x,
          i1.y,
          i1.z,
          o0.x,
          o0.y,
          o0.z,
          i1.x,
          i1.y,
          i1.z,
          i0.x,
          i0.y,
          i0.z,
        );
      } else {
        positions.push(
          o0.x,
          o0.y,
          o0.z,
          i1.x,
          i1.y,
          i1.z,
          o1.x,
          o1.y,
          o1.z,
          o0.x,
          o0.y,
          o0.z,
          i0.x,
          i0.y,
          i0.z,
          i1.x,
          i1.y,
          i1.z,
        );
      }
      for (let k = 0; k < 6; k++) normals.push(normal.x, normal.y, normal.z);
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  return geo;
}

export type BuildDice3DAssemblyOptions = {
  includeD6?: boolean;
  includeCoin?: boolean;
  /** Build the full 7-piece tabletop set (d20, d12, d10, d8, d6, d4, d2 coin). */
  includePolyhedralSet?: boolean;
  d20Radius?: number;
  /** Scale the smaller polyhedra independently of the D20 on the table. */
  polyhedralScale?: number;
  d6HalfSize?: number;
  coinRadius?: number;
  includeLights?: boolean;
  /**
   * Use glossy translucent glass on the live match tabletop instead of Three.js
   * physical `transmission` so rolling dice never trigger a full-scene second pass.
   */
  fastTabletop?: boolean;
};

export type BuiltDice3DAssembly = {
  spec: CosmeticDice3DSpec;
  d20: THREE.Group;
  d12?: THREE.Group;
  d10?: THREE.Group;
  d8?: THREE.Group;
  d6?: THREE.Group;
  d4?: THREE.Group;
  coin?: THREE.Group;
  heroD20Quat: THREE.Quaternion;
  ready: Promise<void>;
  readonly loading: boolean;
  shake(): void;
  animate(
    t: number,
    d20WorldQuat?: THREE.Quaternion,
    d6WorldQuat?: THREE.Quaternion,
  ): void;
  dispose(): void;
};

const SHARED_D20_HERO_QUAT = orientD20(
  20,
  new THREE.Vector3(-0.11, 0.14, 0.984).normalize(),
  new THREE.Vector3(0, 1, 0),
);

/**
 * Build a complete 3D dice assembly (chamfered D20 + optional chamfered D6 +
 * optional double-sided milled D2 Coin) for any of the 18 canonical dice specs.
 * All geometries, materials, and textures are tracked and cleanly released by `dispose()`.
 */
export function buildDice3DAssembly(
  spec: CosmeticDice3DSpec,
  options: BuildDice3DAssemblyOptions = {},
): BuiltDice3DAssembly {
  const {
    includeD6 = true,
    includeCoin = true,
    includePolyhedralSet = false,
    d20Radius = 0.86,
    d6HalfSize = 0.39,
    coinRadius = 0.42,
  } = options;
  const track = createResourceTracker();
  const id: number = finishIds[spec.id] ?? -1;
  if (id === -1) throw Error("Unregistered dice finish " + spec.id);
  const owned: Disposable[] = [];
  const moves: ((t: number) => void)[] = [];
  const finish = createFinish(id, moves);
  const pending: Promise<void>[] = [];
  const base =
    ((import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ?? "/") +
    "dice/";
  const advanced = ![0, 1, 2, 10].includes(id);
  const field =
    advanced && (!spec.cage || includeCoin) && hasDomCanvas()
      ? acquireField(
          base + ([4, 14, 15].includes(id) ? "vapor" : "crystal") + ".bin",
          track,
        )
      : undefined;
  if (field) pending.push(field.then(() => {}));
  const textures = new Map<string, THREE.Texture>();
  function texture(label: string) {
    const cached = textures.get(label);
    if (cached) return cached;
    const path = base + spec.id + "/" + label + ".webp";
    let tex: THREE.Texture;
    if (hasDomCanvas()) {
      let loaded!: () => void, failed!: (error: Error) => void;
      pending.push(
        new Promise<void>((resolve, reject) => {
          loaded = resolve;
          failed = reject;
        }),
      );
      tex = new THREE.TextureLoader().load(path, loaded, undefined, () =>
        failed(Error("Cannot load " + path)),
      );
    } else tex = new THREE.Texture();
    tex.anisotropy = 4;
    if (label.endsWith("-color")) tex.colorSpace = THREE.SRGBColorSpace;
    textures.set(label, tex);
    return track.tex(tex);
  }
  function maps(k: string) {
    const orm = texture(k + "-orm");
    return {
      map: texture(k + "-color"),
      normalMap: texture(k + "-normal"),
      roughnessMap: orm,
      metalnessMap: orm,
      metalness: 1,
      roughness: 1,
    };
  }
  const matCfg = spec.material ?? {};
  function material(k: string, radius: number, coin = false) {
    const m = track.mat(
      new THREE.MeshPhysicalMaterial({
        ...maps(k),
        clearcoat: coin ? 0.42 : (matCfg.clearcoat ?? 0.5) * 0.72,
        clearcoatRoughness: coin
          ? 0.18
          : Math.max(0.23, matCfg.clearcoatRoughness ?? 0.16),
        normalScale: new THREE.Vector2().setScalar(coin ? 0.96 : 0.86),
        envMapIntensity: matCfg.envMapIntensity ?? 1,
      }),
    );
    if (advanced && field)
      pending.push(
        field.then((volume) => finish.reacted(m, id, radius, volume, coin)),
      );
    else if (!advanced && id !== 0) {
      m.customProgramCacheKey = () => "engraved-inlay";
      m.onBeforeCompile = (shader) => {
        shader.fragmentShader = shader.fragmentShader.replace(
          "#include <lights_physical_fragment>",
          "totalEmissiveRadiance+=diffuseColor.rgb*smoothstep(.05,.91,texelRoughness.r)*.07;\n#include <lights_physical_fragment>",
        );
      };
    }
    return m;
  }
  const inset = matCfg.gemBevel ? 0.132 : 0.115;
  const patina = spec.atlas?.borderPatina;
  const border = patina
    ? track.mat(
        new THREE.MeshStandardMaterial({
          ...parseBorderPatinaColor(patina),
          transparent: true,
          roughness: 0.34,
          metalness: 0.65,
          depthWrite: false,
          polygonOffset: true,
          polygonOffsetFactor: -1,
          polygonOffsetUnits: -1,
        }),
      )
    : null;
  const badge =
    spec.cage && ![5, 17].includes(id)
      ? track.mat(
          new THREE.MeshStandardMaterial({
            ...maps("badges"),
            alphaTest: 0.45,
          }),
        )
      : undefined;
  function die(n: DieSides, r: number) {
    const group = new THREE.Group();
    if (spec.cage) {
      const cage = finish.chassis(badge, id, n, owned, moves, !badge);
      cage.scale.setScalar(
        (n === 6 ? r * Math.sqrt(3) : r) /
          (1 + 0.094 * (n === 4 || n === 6 ? 1.46 : n === 8 ? 1.25 : 1)),
      );
      group.add(cage);
      return group;
    }
    const topo = topology(n, r);
    const bevel = n === 20 ? inset : matCfg.gemBevel ? 0.145 : 0.125;
    const geometry = track.geo(
      n === 20
        ? createBeveledD20Geometry(r, inset)
        : n === 6
          ? createBeveledD6Geometry(r, matCfg.gemBevel ? 0.17 : 0.15)
          : createBeveledPolyhedronGeometry(topo, bevel),
    );
    geometry.computeBoundingSphere();
    const shell = new THREE.Mesh(
      geometry,
      material(n === 6 ? "cube" : "poly", geometry.boundingSphere!.radius),
    );
    shell.castShadow = shell.receiveShadow = true;
    group.add(shell);
    if (border && n !== 6)
      group.add(
        new THREE.Mesh(
          track.geo(
            createFaceBorderPatinaGeometry(topo.verts, topo.faces, bevel),
          ),
          border,
        ),
      );
    return group;
  }
  const scale = options.polyhedralScale ?? d20Radius / 0.86;
  const parts = {
    d20: die(20, d20Radius),
    ...(includeD6 ? { d6: die(6, d6HalfSize) } : {}),
    ...(includePolyhedralSet
      ? {
          d4: die(4, 0.44 * scale),
          d8: die(8, 0.48 * scale),
          d10: die(10, 0.48 * scale),
          d12: die(12, 0.5 * scale),
        }
      : {}),
    ...(includeCoin
      ? {
          coin: buildThemedD2Coin(
            spec.coin,
            coinRadius,
            (heads) => material(heads ? "heads" : "tails", coinRadius, true),
            track,
          ),
        }
      : {}),
  };
  // Keep visibility of the outer groups under the caller's control.
  const pieces = Object.values(parts).flatMap((g) => g.children);
  let disposed = false;
  let loading = pending.length > 0;
  if (loading) for (const piece of pieces) piece.visible = false;
  const ready = Promise.all(pending).then(() => {
    loading = false;
    if (!disposed) for (const piece of pieces) piece.visible = true;
  });
  void ready.catch((error) => {
    loading = false;
    if (!disposed) console.error(error);
  });
  return {
    ...parts,
    spec,
    ready,
    get loading() {
      return loading;
    },
    heroD20Quat: SHARED_D20_HERO_QUAT.clone(),
    animate: finish.animate,
    shake: finish.shake,
    dispose() {
      if (disposed) return;
      disposed = true;
      track.disposeAll();
      for (const item of owned) item.dispose();
    },
  };
}

type Disposable = { dispose(): void };
const fields = new Map<
  string,
  { refs: number; data: Promise<THREE.Data3DTexture> }
>();
function acquireField(url: string, track: ResourceTracker) {
  let entry = fields.get(url);
  if (!entry) {
    const data = fetch(url).then(async (response) => {
      if (!response.ok) throw Error("Missing dice field " + url);
      const bytes = new Uint8Array(await response.arrayBuffer());
      if (bytes.length !== 96 ** 3 * 4)
        throw Error("Invalid dice field " + url);
      const tex = new THREE.Data3DTexture(bytes, 96, 96, 96);
      tex.format = THREE.RGBAFormat;
      tex.minFilter = tex.magFilter = THREE.LinearFilter;
      tex.wrapS = tex.wrapT = tex.wrapR = THREE.RepeatWrapping;
      tex.needsUpdate = true;
      return tex;
    });
    entry = { refs: 0, data };
    fields.set(url, entry);
  }
  entry.refs++;
  track.onDispose(() => {
    if (--entry.refs === 0) {
      fields.delete(url);
      void entry.data.then(
        (t) => t.dispose(),
        () => {},
      );
    }
  });
  return entry.data;
}

export type DieSides = 4 | 6 | 8 | 10 | 12 | 20;
const V = THREE.Vector3,
  tau = 2 * Math.PI,
  zAxis = new V(0, 0, 1),
  yAxis = new V(0, 1, 0);

function topology(n: DieSides, radius = 1): PolyhedronTopology {
  if (n !== 6)
    return {
      4: getD4Topology,
      8: getD8Topology,
      10: getD10Topology,
      12: getD12Topology,
      20: getIcosahedronTopology,
    }[n](radius);
  return {
    verts: [
      [-1, -1, 1],
      [1, -1, 1],
      [1, 1, 1],
      [-1, 1, 1],
      [-1, -1, -1],
      [1, -1, -1],
      [1, 1, -1],
      [-1, 1, -1],
    ].map((x) => new V(...x).normalize().multiplyScalar(radius)),
    faces: [
      [0, 1, 2, 3],
      [5, 4, 7, 6],
      [3, 2, 6, 7],
      [4, 5, 1, 0],
      [1, 5, 6, 2],
      [4, 0, 3, 7],
    ],
    faceNumbers: [6, 1, 5, 2, 4, 3],
  };
}

export function dieLanding(sides: DieSides, face: number): THREE.Quaternion {
  if (sides === 20) return d20Landing(face);
  const t = topology(sides);
  const indices = t.faces[t.faceNumbers.indexOf(face)];
  if (!indices) throw new RangeError("Invalid die face");
  const pts = indices.map((i) => t.verts[i]!);
  const normal = new V()
    .crossVectors(pts[1]!.clone().sub(pts[0]!), pts[2]!.clone().sub(pts[0]!))
    .normalize();
  const center = pts
    .reduce((c, p) => c.add(p), new V())
    .divideScalar(pts.length);
  const up =
    sides === 6 ? pts[2]!.clone().sub(pts[1]!) : pts[0]!.clone().sub(center);
  up.projectOnPlane(normal).normalize();
  const local = new THREE.Matrix4().makeBasis(
    up.clone().cross(normal),
    up,
    normal,
  );
  return new THREE.Quaternion().setFromRotationMatrix(
    new THREE.Matrix4().makeRotationX(-Math.PI / 2).multiply(local.transpose()),
  );
}

const finishIds: Record<string, number> = {
  "default-dice-classic-cream": 0,
  "default-dice-classic-charcoal": 1,
  "patreon-01-initiate-dice": 2,
  "patreon-02-adept-dice": 3,
  "patreon-03-mage-dice": 4,
  "patreon-04-archmage-dice": 5,
  "patreon-05-benefactor-dice": 6,
  "store-dice-molten-ember-obsidian": 7,
  "store-dice-white-marble": 8,
  "store-dice-dark-onyx": 9,
  "store-dice-astral-brass-enamel": 10,
  "store-dice-labradorite-relic": 11,
  "store-dice-opalite-moonstone-store": 12,
  "store-dice-dichroic-prism-crystal": 13,
  "store-dice-aurora-nebula-resin": 14,
  "store-dice-living-flame-glass": 15,
  "store-dice-hollow-filigree-cage-ruby": 16,
  "store-dice-chrono-astrolabe-cage": 17,
};
const activeField = `
varying vec3 originalPos;
varying vec3 eyeLocal;varying vec3 gravity;varying vec3 east;
uniform highp sampler3D field;
uniform float clockT;
uniform float dieRadius;
uniform vec3 lampDir;
uniform float lampPower;
uniform vec4 movement;
float sat(float x){return clamp(x,0.,1.);}
mat2 rot(float t){float a=sin(t),b=cos(t);return mat2(b,-a,a,b);}
vec3 mineral(vec3 p,vec3 ray,float glint,float coat) {
 vec3 q=p*.44+.5;
 vec4 a=texture(field,q),b=texture(field,q+ray*.086),c=texture(field,q*1.71+ray*.138);
 float rift=max(a.y,max(b.y*.6,c.y*.4));
 float grain=(a.z-.5)*.68+(b.w-.5)*.44+(c.z-.5)*.19;
 float layer=sin(dot(q,vec3(11.,19.,6.))+grain*4.5);
 float vein=pow(max(0.,1.-abs(layer)),5.);
 float hair=pow(max(0.,1.-abs(sin(dot(q,vec3(-5.,36.,12.))+grain*7.))),30.);
 float spectral=sat(.5+grain+.48*sin(6.*glint+q.x*4.+q.z*3.+2.*a.x));
 float power=.42+lampPower*(.12+.66*glint);
 #if KIND==12
  // A smooth ivory ground. The warm and cool flashes travel at slightly different depths.
  vec3 l=normalize(vec3(dot(east,lampDir),dot(gravity,lampDir),dot(cross(east,gravity),lampDir)));
  vec3 h=normalize(eyeLocal+l);
  vec3 u=normalize(vec3(.68,.36,-.65));
  vec3 v=normalize(vec3(-.48,.87,.08));
  vec3 farLayer=texture(field,q*.71+ray*.18).zxy;
  float facet=abs(dot(normalize(cross(dFdx(p),dFdy(p))),eyeLocal));
  float slip=dot(p,u)*.63+dot(p,v)*.17+.43*dot(h,u)+.25*dot(h,vec3(.7,-.2,.45));
  float drift=slip+.12*sin(4.2*dot(p,v)+2.*h.y)+.105*(farLayer.x-.5)+.056*(c.z-.5)+.036*(b.x-.5);
  float phase=drift+.15*dot(h,vec3(-.1,.5,.6))-.061+.063*(glint-.5)+.115*(facet-.77);
  float primary=exp(-pow(abs(phase)*4.22,2.));
  float secondary=exp(-pow(abs(drift-.47+.07*sin(4.*p.z))*6.4,2.));
  vec3 hue=.5+.5*cos(vec3(.15,2.15,4.3)+phase*13.4+2.48+.48*farLayer.x);
  vec3 spectrum=mix(vec3(.009,.086,.75),hue*hue*hue, .80);
  vec3 white=mix(vec3(.29,.39,.54),vec3(.76,.83,.9),smoothstep(.26,1.,facet*.71+glint*.38))*(.88+.075*grain+.072*farLayer.y);
  float incidence=smoothstep(.03,.94,lampPower)*(.82+.18*glint);
  float slice=.73*primary*incidence;
  vec3 layers=mix(white,.018+spectrum*1.02,slice);
  layers=mix(layers,vec3(.21,.53,1.19),secondary*.39*incidence);
  return layers+vec3(.022,.025,.041)*primary*primary*incidence+vec3(.13,.18,.23)*pow(1.-facet,3.);
 #elif KIND==7
  // Parallax through the crust. The inner channel moves independently of its charred lip.
  vec3 rock=q*.91+.019*vec3(a.z,a.w,b.z);
  vec4 shell=texture(field,rock);
  float mouth=smoothstep(.105,.83,shell.y);
  float depth=0.,heat=0.;
  for(int j=0;j<5;j++){
    float level=(float(j)+.5)*.20;
    vec3 pt=rock+ray*.041*level;
    vec4 vent=texture(field,pt);
    float ch=vent.y*(1.-level*.35);
    float flow=texture(field,pt*1.72+vec3(clockT*.096,-clockT*.073,level*.035)).w;
    float drip=.5+.5*sin(15.*flow+13.*pt.z+4.*pt.y+clockT*2.3);
    float t=smoothstep(.24,.86,flow)*.59+drip*.24+.17;
    heat=max(heat,t*ch);
    depth+=vent.y*.18;
  }
  float leak=(.26+heat*1.16)*mouth;
  vec3 bed=vec3(.010,.007,.013)*(.59+shell.x*.9)+vec3(.18,.012,.001)*shell.y;
  vec3 lava=mix(vec3(.85,.032,.001),vec3(2.8,.39,.008),smoothstep(.1,.76,heat));
  lava=mix(lava,vec3(4.2,1.64,.085),smoothstep(.58,.97,heat));
  return bed+lava*(leak*.91+depth*.14)+vec3(.13,.012,.003)*pow(shell.y,.58);
 #elif KIND==9
  vec3 l=normalize(vec3(dot(east,lampDir),dot(gravity,lampDir),dot(cross(east,gravity),lampDir)));
  vec3 h=normalize(eyeLocal+l);
  vec3 axis=normalize(vec3(-.42,.89,.3));
  float slope=dot(p,axis);
  float bed=slope*12.8+2.25*sin(p.x*3.5+p.z*2.4+1.1)+.76*sin(p.z*5.-p.y)+grain*1.15;
  float wave=.5+.5*sin(bed);
  float stria=.5+.5*sin(bed*3.+.3*sin(7.*p.x));
  float flash=pow(.5+.5*cos(bed*.42+dot(h,axis)*7.+dot(h,p)*2.8),3.);
  float sweep=flash*(.32+.68*glint)*sat(lampPower);
  vec3 band=mix(vec3(.004,.004,.008),vec3(.036,.04,.048),smoothstep(.12,1.,wave));
  band+=vec3(.075,.098,.126)*sweep*(.28+wave*.72);
  band+=vec3(.049,.064,.078)*pow(stria,9.)*(.21+.79*sweep);
  float seam=pow(.5+.5*sin(bed+.68),48.)*smoothstep(.25,.66,b.w);
  return band+vec3(.56,.32,.12)*seam*(.4+.94*sweep);



 #elif KIND==11
  float flash=pow(sat(.52+.49*cos((glint*1.5+grain*.46+a.x*.47+q.y*.55)*6.28)),1.65);
  vec3 lab=mix(vec3(.013,.04,.15),vec3(.002,.54,.51),spectral);
  lab=mix(lab,vec3(.85,.45,.065),smoothstep(.61,.91,a.x)*smoothstep(.44,.78,b.z));
  return (vec3(.012,.028,.038)+lab*(.105+flash*1.65)*power)*(1.-rift*.83)+vec3(.05,.13,.16)*c.y;
 #elif KIND==13
  vec3 prism=.5+.5*cos(vec3(1.3,3.4,5.6)+7.*(grain*.66+a.x*.26+spectral*.36+glint*.58+q.y*.3));
  return vec3(.035,.017,.09)+prism*prism*(.09+.32*glint+.14*b.x)*power+vec3(.15,.26,.33)*pow(c.y,2.)*coat;
 #else
  vec3 base=KIND==3?vec3(.018,.07,.126):vec3(.44,.58,.76);
  vec3 moon=KIND==3?vec3(.03,.46,.84):vec3(.36,.32,.76);
  float wave=pow(sat(.5+.5*cos(glint*6.4+q.x*5.+q.z*4.+grain*3.)),2.);
  vec3 silk=mix(moon,vec3(.72,.38,.36),smoothstep(.56,.81,c.w))*wave;
  return base*(.74+b.w*.35+grain*.36)+silk*power+vec3(.12,.23,.28)*(b.z*a.y*.34+hair*.11)+vec3(.37,.56,.72)*pow(wave,5.)*.54;
 #endif
}
uniform vec3 reaction;
float gauss(float x){return exp(-x*x);}
float hash21(vec2 c){
 vec3 s=fract(vec3(c.x,c.y,c.x)*vec3(.1031,.1030,.0973));
 s+=dot(s,s.yzx+33.33);
 return fract((s.x+s.y)*s.z);
}
// Project the volumetric shock front along the refracted ray.
vec3 nova(vec3 p,vec3 ray,float age,float seed){
 float expansion=1.-exp(-2.65*age);
 float wave=.044+.79*expansion;
 float ramp=smoothstep(0.,.12,age);
 float cooling=1.-smoothstep(.56,2.16,age);
 vec3 result=vec3(0.);
 float start=max(0.,-dot(p,ray)-.87);
 float closest=length(cross(p,ray));
 vec3 center=p-ray*dot(p,ray);
 float radius=max(closest,.0001);
 float flash=ramp*(1.-smoothstep(.10,.91,age));
 float core=.044+.15*gauss((age-.24)*5.);
 vec3 whiteFire=vec3(1.76,1.76,2.4);
 result+=whiteFire*flash*(gauss(radius/core)*2.45+.20*gauss(radius/(2.4*core)));
 // Filaments radiate from a common center. Each shell sees a different gas density.
 for(int j=0;j<22;j++){
  vec3 x=p+ray*(start+(float(j)+.5)*.0791);
  float d=length(x);
  vec3 radial=x/max(.001,d);
  vec3 uvw=radial*.37+seed*.31;
  vec4 thread=texture(field,uvw+x*.14);
  vec4 gas=texture(field,x*(.94-.38*expansion)+.17*thread.xyz+.25*seed);
  float diff=d-wave+.19*(thread.x-.5)+.16*(gas.w-.5);
  float front=gauss(diff/(.048+.034*age));
  float layer=gauss((diff+.14)/.17)*smoothstep(.30,.80,gas.x);
  float lobe=.12+.88*smoothstep(.23,.75,thread.g);
  float wall=1.-smoothstep(.69,.92,d);
  vec3 color=mix(vec3(.19,.025,.88),vec3(.008,.63,1.3),smoothstep(.26,.73,thread.r));
  color=mix(color,vec3(1.,.025,.45),smoothstep(.40,.82,gas.g));
  float filament=pow(thread.b,7.)*smoothstep(.25,.75,thread.a);
  float warmth=(.026+.24*filament)*gauss((diff+.24)/.27);
  result+=wall*lobe*(.13+.72*smoothstep(.23,.83,gas.b))*(color*(.18*front+.072*layer+.76*warmth)+whiteFire*(.046*front*filament+.022*pow(gas.r,5.)));
 }
 // Fast ejecta. Each ray has a fixed direction, travel speed and short tail.
 vec3 right=normalize(east-ray*dot(east,ray));
 vec3 up=cross(right,ray);
 vec2 point=vec2(dot(center,right),dot(center,up));
 float theta=atan(point.y,point.x+.00001)/6.2831853+.5;
 for(int k=0;k<3;k++){
  float fk=float(k);
  float a=(theta+seed*.17+fk*.071)*43.;
  vec2 cell=vec2(mod(floor(a),43.),fk*11.+seed);
  float h=hash21(cell);
  float y=(fract(a)-(.17+.66*hash21(cell+13.5)))*radius;
  float tip=wave*(.44+.68*h)+age*.058;
  float trail=radius-tip;
  float narrow=.006+.009*h;
  float star=gauss(y/narrow)*gauss(trail/.011);
  float rayLight=gauss(y/(.59*narrow))*gauss(trail/(trail<0.?.055+.14*h:.012));
  vec3 tint=mix(vec3(1.6,.19,.68),vec3(.12,1.18,2.12),h);
  result+=(whiteFire*star*1.07+tint*rayLight*.91)*smoothstep(.12,.34,h)*smoothstep(.014,.17,radius);
 }
 return result*ramp*cooling;
}
// Buoyant, upward-travelling fronts with hot bases and turbulent tapered tips.
vec3 inferno(vec3 p,vec3 ray,float age,float seed){
 vec3 color=vec3(0.);
 float pass=1.;
 float start=max(0.,-dot(p,ray)-.88);
 float lift=age*1.07;
 float swell=smoothstep(.015,.46,age)*(1.-smoothstep(1.18,2.52,age));
 for(int j=0;j<24;j++){
  vec3 x=p+ray*(start+(float(j)+.5)*.0733);
  float wall=1.-smoothstep(.75,.925,length(x));
  vec3 q=vec3(dot(east,x),dot(gravity,x),dot(cross(east,gravity),x));
  q.yz=rot(-.82)*q.yz;
  vec3 v=vec3(q.x*.76,q.y*.33-lift*.61,q.z*.74)+vec3(seed,.1,.34);
  vec4 gas=texture(field,v*.81);
  vec4 flame=texture(field,v*1.48+vec3(gas.w-.5,gas.z-.5,gas.x-.5)*.21);
  vec4 wick=texture(field,v*2.14+flame.rga*.14);
  float noise=(gas.x-.5)*1.28+(flame.w-.5)*.83+(wick.x-.5)*.32;
  float front=1.-smoothstep(-.19,.12,q.y+.91-age*3.6-.54*noise);
  float bed=.47-q.y*.58-length(q.xz)*.68+noise;
  float hot=smoothstep(-.17,.75,bed+.24*swell);
  float edge=gauss((bed-.23)*6.4);
  float depth=front*wall*(.036*hot+.17*edge+.115*hot*hot);
  vec3 heat=mix(vec3(.62,.007,.001),vec3(1.56,.051,.001),hot);
  heat=mix(heat,vec3(3.26,.74,.026),edge*.91);
  heat+=vec3(2.08,.96,.17)*smoothstep(.61,1.15,bed)*.64;
  float cone=1.-smoothstep(.035,.23,abs(heat.x*.045+flame.r-.56));
  float curl=smoothstep(.15,.78,gas.w+wick.z*.13);
  color+=heat*depth*pass*(.14+.74*curl+.19*cone);
  pass*=1.-depth;
  float spark=smoothstep(.862,.989,wick.a)*smoothstep(.32,.61,gas.r);
  color+=vec3(2.6,.82,.11)*spark*wall*front;
 }
 return color;
}

vec3 plume(vec3 p,vec3 ray){
 float energy=movement.z;
 float t=clockT;
 vec3 localForce=east*movement.x+gravity*movement.y;
 vec3 spinAxis=normalize(gravity+east*.31);
 vec3 forward=normalize(cross(east,gravity));
 float start=max(0.,-dot(ray,p)-.83);
 vec3 col=vec3(0.);float passT=1.;
 for(int j=0;j<20;j++){
  vec3 q=p+ray*(start+.04+float(j)*.083);
  float skin=1.-smoothstep(.47,.78,length(q));
  vec3 bead=q;
  float swirl=movement.w;
  // Accelerating the shell displaces the core. Turbulence lingers after the shell stops.
  q-=localForce*(.55-.26*length(q));
  float turn=energy*(.85*sin(t*4.2+q.y*4.4)+.44*cos(t*2.3+q.x*6.));
  q=q*cos(turn)+cross(spinAxis,q)*sin(turn)+spinAxis*dot(spinAxis,q)*(1.-cos(turn));
  q+=energy*.085*sin(q.yzx*9.+vec3(3.1,4.2,2.9)*t);
  if(energy>.004){
    vec3 motes=vec3(dot(bead,east),dot(bead,gravity),dot(bead,forward));
    motes.xy-=movement.xy*.37;
    motes.xz=rot(swirl+energy*motes.y*1.9)*motes.xz;
    motes.y+=.24*swirl;
    vec4 grains=texture(field,motes*1.52+vec3(.31,.00,.47));
    float spark=smoothstep(.895,.98,grains.a)*smoothstep(.51,.72,grains.r);
    vec3 tint=KIND==15?vec3(3.9,.86,.09):KIND==4?vec3(.54,1.73,3.9):vec3(1.1,2.1,2.8);
    col+=energy*skin*spark*tint;
  }
   #if KIND==15
    q=vec3(dot(east,q),dot(gravity,q),dot(cross(east,gravity),q));
    q.yz=rot(-.72)*q.yz;
   #endif

  #if KIND==15
   vec3 f=q*vec3(.78,.49,.75);
   f.y-=t*.23+energy*.38;f.xz=rot(energy*q.y*3.8)*f.xz;
   vec4 w=texture(field,f*.67+vec3(.01,t*.093,.4));
   f.xz+=.36*(w.rb-.5)+vec2(.094*sin(t*2.+q.y*7.),.04*cos(t*1.7))*q.y;
   vec4 n=texture(field,f);
   float radius=length(q.xz+(w.rg-.5)*vec2(.45,.31));
   float burn=sat(.72-q.y*.55-radius*(1.79-.34*energy)+(n.r-.5)*1.44+(n.b-.5)*.43);
   float alpha=skin*burn*.28;
   vec3 local=mix(vec3(1.08,.019,.001),vec3(2.18,.236,.004),smoothstep(.13,.53,burn));
   local=mix(local,vec3(3.6,1.48,.18),smoothstep(.58,.94,burn));
   local+=vec3(.02,.15,.68)*smoothstep(.25,.66,-q.y);
   col+=local*passT*alpha;passT*=1.-alpha;
   col+=vec3(.9,.27,.025)*smoothstep(.94,.997,n.g)*smoothstep(.1,.67,q.y)*skin;
  #else
   q.xz=rot(t*.24+q.y*.8+energy*(q.y*4.+sin(t*3.)))*q.xz;
   vec4 a=texture(field,q*.42+vec3(.31,-t*.036,.12));
   vec4 b=texture(field,q*.69+.26*a.rgb+vec3(t*.022,.52,.05));
   float ribbon=1.-abs(q.y+.25*sin(q.x*4.+q.z*2.+t*.57)+(a.w-.5)*.91);
   float alpha=skin*smoothstep(.64,1.,ribbon)*(.21+.79*b.r)*.48;
   #if KIND==4
    vec3 local=mix(vec3(.021,.052,.37),vec3(.03,.64,1.92),smoothstep(.34,.82,b.x));
    float bolt=pow(1.-abs(a.b-.48),51.)*smoothstep(.28,.73,b.g);
    local+=vec3(.52,1.72,2.9)*bolt*(.53+.47*cos(t*4.+q.x*3.)+energy*(1.2+.75*sin(t*17.)));
   #else
    vec3 local=mix(vec3(.27,.016,.74),vec3(.008,1.19,.86),smoothstep(.31,.78,a.r+.14*q.x));
    local=mix(local,vec3(1.55,.12,.46),smoothstep(.55,.87,b.g));
    local*=.15+.32*energy+1.02*smoothstep(.82,.99,ribbon);
    local*=.24+1.07*smoothstep(.19,.77,b.g);
    local+=vec3(.25,.52,.68)*pow(b.b,17.)*smoothstep(.43,.84,a.r);
   #endif
   col+=local*alpha*passT;passT*=1.-alpha;
   col+=vec3(1.4,1.52,1.67)*smoothstep(.932,.995,b.a)*skin*.43;
  #endif
 }
 #if KIND==15
 return col*.75;
 #else
 return col*.86;
 #endif
}
`;

function createFinish(index: number, moves: ((t: number) => void)[]) {
  const dir = { value: new V(-8, 42, 16).normalize() },
    time = { value: 0 },
    energy = { value: 1 };
  const effect = { value: new V(2.8, 0, 0) },
    movement = { value: new THREE.Vector4() };
  let last: number | undefined;
  function shake() {
    effect.value.set(0, 1, Math.random() * tau);
  }
  function animate(t: number) {
    const dt = last === undefined ? 0 : Math.max(0, t - last);
    last = t;
    time.value = t;
    const age = (effect.value.x = Math.min(2.8, effect.value.x + dt));
    if (index === 4) {
      const decay = Math.exp(-age * 1.55) * effect.value.y;
      movement.value.set(
        Math.sin(age * 10) * 0.65 * decay,
        Math.sin(age * 7) * 0.42 * decay,
        decay,
        3.65 * (1 - decay),
      );
    }
    for (const move of moves) move(t);
  }
  function reacted(
    m: THREE.MeshPhysicalMaterial,
    id: number,
    radius: number,
    volume: THREE.Data3DTexture,
    coin = false,
  ) {
    const isCore = [4, 14, 15].includes(id);
    const kind = id === 16 || id === 6 ? 7 : id === 5 || id === 17 ? 13 : id;
    m.transparent = false;
    m.opacity = 1;
    m.depthWrite = true;
    m.emissive.set(0);
    m.emissiveMap = null;
    m.clearcoat = 0.66;
    m.clearcoatRoughness = 0.17;
    m.iridescence = kind === 13 ? 0.43 : 0;
    m.customProgramCacheKey = () => `dice-finish-${id}-${coin}`;
    m.onBeforeCompile = (s) => {
      s.uniforms.field = { value: volume };
      s.uniforms.clockT = time;
      s.uniforms.dieRadius = { value: radius };
      s.uniforms.lampDir = dir;
      s.uniforms.lampPower = energy;
      s.uniforms.movement = movement;
      s.uniforms.reaction = effect;
      s.vertexShader =
        "varying vec3 originalPos;varying vec3 eyeLocal;varying vec3 gravity;varying vec3 east;\n" +
        s.vertexShader.replace(
          "#include <begin_vertex>",
          `#include <begin_vertex>
   originalPos=position;eyeLocal=normalize(transpose(mat3(modelViewMatrix))*vec3(0.,0.,1.));
   gravity=normalize(transpose(mat3(modelMatrix))*vec3(0.,1.,0.));
   east=normalize(transpose(mat3(modelMatrix))*vec3(1.,0.,0.));`,
        );
      s.fragmentShader =
        "#define KIND " +
        kind +
        "\n" +
        activeField +
        "\n" +
        s.fragmentShader.replace(
          "#include <lights_physical_fragment>",
          `
   vec3 p=originalPos/dieRadius;
   vec3 look=-normalize(eyeLocal);
   vec3 sampleRay=refract(look,normalize(-look+.38*normalize(p+vec3(.00001))),.66);
   vec3 key=mat3(viewMatrix)*normalize(lampDir);
   float gl=sat(dot(normal,key));
   float coat=pow(1.-sat(dot(normal,normalize(vViewPosition))),2.);
   float accent=smoothstep(.07,.89,texelRoughness.r);
   float preserve=smoothstep(.005,.29,texelRoughness.r);
   vec2 pix=1./vec2(textureSize(roughnessMap,0));
   float border=0.;
   for(int i=0;i<6;i++){
    float theta=float(i)*1.0472;
    border=max(border,texture2D(roughnessMap,vRoughnessMapUv+pix*vec2(cos(theta),sin(theta))*2.6).r);
   }
   float shade=smoothstep(.11,.65,border)*(1.-accent);
   ${coin ? "preserve=max(preserve,smoothstep(.741,.778,length(p.xz)));" : ""}
   vec3 stone=mineral(p,sampleRay,gl,coat);
   vec3 inner=vec3(0.);
   ${
     isCore
       ? `inner=plume(p,sampleRay)*(1.-smoothstep(.50,.81,length(cross(p,look))));

    if(reaction.x<2.8 && reaction.y>0.){
      float age=reaction.x;
      float sideFade=1.-smoothstep(.70,.95,length(cross(p,look)));
      #if KIND==14
       float moment=smoothstep(.0,.21,age)*(1.-smoothstep(.70,2.1,age))*reaction.y;
       inner=inner*(1.-.79*moment)+nova(p,sampleRay,age,reaction.z)*sideFade*reaction.y;
      #elif KIND==15
       float fill=smoothstep(.0,.29,age)*(1.-smoothstep(1.07,2.76,age))*reaction.y;
       inner=inner*(1.-fill*.65)+inferno(p,sampleRay,age,reaction.z)*sideFade*fill;
      #endif
    }
    stone=${id === 15 ? "vec3(.033,.005,.009)" : "vec3(.007,.014,.068)"}+0.018*stone;`
       : ""
   }
   ${coin ? `stone=mix(diffuseColor.rgb,stone,${[5, 6, 16, 17].includes(id) ? ".15" : ".48"});inner*=.36;` : ""}
   roughnessFactor=mix(${coin ? ".245" : ".16"}+roughnessFactor*.24,roughnessFactor,preserve);
   metalnessFactor=mix(${coin ? ".48" : ".12"},metalnessFactor,preserve);
   #if KIND==12
    roughnessFactor=mix(.175,roughnessFactor,preserve);
    metalnessFactor=mix(.025,metalnessFactor,preserve);
   #elif KIND==9
    roughnessFactor=mix(.145,roughnessFactor,preserve);
   #endif
   vec3 ink=diffuseColor.rgb;
   stone*=1.-shade*.85;
   inner*=1.-shade*.96;
   diffuseColor.rgb=mix(stone,ink,preserve);
   totalEmissiveRadiance=inner*(1.-preserve)+stone*(1.-preserve)*${id === 7 ? ".74" : id === 12 ? ".062" : id === 11 || id === 13 ? ".14" : ".045"}+
      ink*accent*${[8, 12].includes(id) ? ".0" : ".19"};
   #include <lights_physical_fragment>`,
        );
    };
    m.needsUpdate = true;
  }

  function jewel(color: number, light: number) {
    const m = new THREE.MeshPhysicalMaterial({
      color,
      metalness: 0.18,
      roughness: 0.14,
      clearcoat: 0.91,
      clearcoatRoughness: 0.065,
      flatShading: true,
      emissive: light,
      emissiveIntensity: 0.29,
    });
    m.onBeforeCompile = (s) => {
      s.uniforms.clockT = time;
      s.fragmentShader =
        "uniform float clockT;\n" +
        s.fragmentShader.replace(
          "#include <lights_physical_fragment>",
          `
    vec3 spark=reflect(-normalize(vViewPosition),normal);
    float glint=pow(abs(sin(spark.x*6.+spark.z*3.8+clockT*.55)),15.);
    float flash=smoothstep(.65,.95,abs(dot(spark,normalize(vec3(.4,.62,.4)))));
    totalEmissiveRadiance+=diffuseColor.rgb*(glint*1.8+flash*.83)+vec3(.46,.34,.23)*flash*glint;
    #include <lights_physical_fragment>`,
        );
    };
    return m;
  }
  let projectionMaterial: THREE.Material | undefined;
  function chassis(
    plateMaterial: THREE.Material | undefined,
    id: number,
    n: DieSides,
    owned: Disposable[],
    animate: ((t: number) => void)[],
    holo = false,
  ) {
    const chrono = id === 5 || id === 17,
      white = id === 5,
      crimson = id === 16;
    const { verts, faces, faceNumbers } = topology(n);
    const badge =
      plateMaterial ?? (projectionMaterial ??= projection(id, owned));
    const g = new THREE.Group();
    const mat = (c: number, m = 0.86, r = 0.245) =>
      new THREE.MeshStandardMaterial({ color: c, metalness: m, roughness: r });
    const metal = mat(white ? 0xe4efff : crimson ? 0xd48f55 : 0xe0ac55);
    const edge = mat(
      chrono ? 0x395070 : crimson ? 0x753340 : 0xb06523,
      0.81,
      0.27,
    );
    const bright = mat(white ? 0xffdd84 : 0xffde94, 0.78, 0.185);
    const gem = chrono
      ? jewel(white ? 0x7639dd : 0x043970, white ? 0x8628ff : 0x0784dd)
      : jewel(crimson ? 0xb60734 : 0xe61332, 0xcf0128);
    const dark = mat(chrono ? 0x091d33 : 0x280c11, 0.54, 0.27);
    owned.push(metal, edge, bright, gem, dark);
    const batches = new Map<THREE.Material, THREE.BufferGeometry[]>();
    const add = (geo: THREE.BufferGeometry, m: THREE.Material) => {
      if (!batches.has(m)) batches.set(m, []);
      const ready = geo.index ? geo.toNonIndexed() : geo;
      if (geo.index) geo.dispose();
      batches.get(m)!.push(ready);
    };
    function flush(group: THREE.Group) {
      for (const [m, arr] of batches) {
        const merged = mergeGeometries(arr, false);
        arr.forEach((x) => x.dispose());
        const mesh = new THREE.Mesh(merged, m);
        owned.push(merged);
        mesh.castShadow = m !== badge;
        mesh.receiveShadow = m !== badge;
        group.add(mesh);
      }
      batches.clear();
    }
    const place = (geo: THREE.BufferGeometry, p: THREE.Vector3) =>
      geo.translate(p.x, p.y, p.z);
    function post(
      u: THREE.Vector3,
      v: THREE.Vector3,
      r: number,
      m: THREE.Material,
    ) {
      const geo = new THREE.CylinderGeometry(r, r, u.distanceTo(v), 9);
      geo.applyQuaternion(
        new THREE.Quaternion().setFromUnitVectors(
          yAxis,
          v.clone().sub(u).normalize(),
        ),
      );
      add(place(geo, u.clone().lerp(v, 0.5)), m);
    }
    function band(
      center: THREE.Vector3,
      direction: THREE.Vector3,
      r: number,
      thick: number,
      m: THREE.Material,
      steps = 18,
    ) {
      const geo = new THREE.TorusGeometry(r, thick, 6, steps);
      geo.applyQuaternion(
        new THREE.Quaternion().setFromUnitVectors(zAxis, direction),
      );
      add(place(geo, center), m);
    }
    const ball = (p: THREE.Vector3, r: number, m: THREE.Material) =>
      add(place(new THREE.IcosahedronGeometry(r, 1), p), m);
    const seen = new Set();
    const large = n === 4 || n === 6;
    const f =
      n === 20 ? 1 : n === 12 ? 1.06 : n === 10 ? 1.01 : large ? 1.46 : 1.25;
    for (const v of verts) {
      const normal = v.clone().normalize();
      ball(v, 0.068 * f, edge);
      band(
        v.clone().addScaledVector(normal, 0.028 * f),
        normal,
        0.061 * f,
        0.013 * f,
        bright,
      );
      ball(v.clone().addScaledVector(normal, 0.047 * f), 0.047 * f, gem);
    }
    faces.forEach((face, idx) => {
      const pts = face.map((i) => verts[i]!);
      const mid = pts
        .reduce((x, y) => x.add(y), new V())
        .divideScalar(pts.length);
      const normal = new V()
        .crossVectors(
          pts[1]!.clone().sub(pts[0]!),
          pts[2]!.clone().sub(pts[0]!),
        )
        .normalize();
      const up = pts[0]!.clone().sub(mid).projectOnPlane(normal).normalize();
      if (n === 6) up.copy(pts[2]!).sub(pts[1]!).normalize();
      const right = up.clone().cross(normal).normalize();
      for (let j = 0; j < pts.length; j++) {
        const k = (j + 1) % pts.length,
          p = pts[j]!,
          q = pts[k]!;
        const name = [face[j], face[k]].sort().join("/");
        const axis = q.clone().sub(p).normalize();
        if (!seen.has(name)) {
          seen.add(name);
          post(p, q, (chrono ? 0.029 : 0.021) * f, metal);
          for (const t of [0.085, 0.136, 0.5, 0.864, 0.915]) {
            const ctr = p.clone().lerp(q, t);
            band(
              ctr,
              axis,
              (chrono ? 0.031 : 0.022) * f,
              0.008 * f,
              t === 0.5 ? bright : edge,
              10,
            );
          }
        }
        const v = p.clone().lerp(q, 0.5);
        const side = mid.clone().sub(v);
        const coord = (u: number, h: number) =>
          p.clone().lerp(q, u).addScaledVector(side, h);
        if (chrono) {
          post(coord(0.13, 0), coord(0.25, 0.23), 0.012 * f, bright);
          post(coord(0.25, 0.23), coord(0.75, 0.23), 0.014 * f, edge);
          post(coord(0.75, 0.23), coord(0.87, 0), 0.012 * f, bright);
          for (const t of [0.31, 0.405, 0.5, 0.595, 0.69])
            post(
              coord(t, 0.18),
              coord(t, t === 0.5 ? 0.34 : 0.255),
              0.009 * f,
              metal,
            );
        } else {
          for (const sign of [1, -1]) {
            const c = (u: number, h: number) =>
              coord(sign === 1 ? u : 1 - u, h);
            const curve = new THREE.CatmullRomCurve3([
              c(0.095, 0),
              c(0.2, 0.13),
              c(0.29, 0.36),
              c(0.405, 0.36),
              c(0.435, 0.19),
              c(0.365, 0.128),
              c(0.334, 0.215),
              c(0.365, 0.249),
            ]);
            add(new THREE.TubeGeometry(curve, 19, 0.0105 * f, 5, false), metal);
            ball(c(0.365, 0.249), 0.015 * f, bright);
            const petal = new THREE.QuadraticBezierCurve3(
              c(0.18, 0.1),
              c(0.45, 0.015),
              c(0.5, 0.28),
            );
            add(new THREE.TubeGeometry(petal, 9, 0.007 * f, 5, false), bright);
          }
        }
        ball(coord(0.5, 0.25), 0.022 * f, gem);
      }
      const center = mid
        .clone()
        .addScaledVector(up, holo ? 0 : -0.068 * f)
        .addScaledVector(normal, holo ? 0.062 : 0.023);
      const radius = (n === 12 ? 0.153 : n === 10 ? 0.137 : 0.142) * f;
      if (!holo) {
        const plate = new THREE.CylinderGeometry(
          radius,
          radius * 0.97,
          0.033,
          chrono ? 12 : 36,
        );
        plate.applyQuaternion(
          new THREE.Quaternion().setFromUnitVectors(yAxis, normal),
        );
        add(place(plate, center), dark);
        band(
          center.clone().addScaledVector(normal, 0.015),
          normal,
          radius,
          0.012,
          bright,
          chrono ? 12 : 32,
        );
        const anchors = pts
          .slice()
          .sort((p, q) => up.dot(p) - up.dot(q))
          .slice(0, 2);
        for (const anchor of anchors) post(anchor, center, 0.012 * f, metal);
      }
      const size = radius * (holo ? 4.1 : 2.62);
      const geo = new THREE.PlaneGeometry(size, size);
      geo.applyMatrix4(
        new THREE.Matrix4()
          .makeBasis(right, up, normal)
          .setPosition(center.clone().addScaledVector(normal, 0.019)),
      );
      const uv = geo.attributes.uv!,
        j = faceNumbers[idx]! - 1;
      for (let k = 0; k < uv.count; k++)
        uv.setXY(
          k,
          ((j % 4) + uv.getX(k)) / 4,
          (4 - Math.floor(j / 4) + uv.getY(k)) / 5,
        );
      add(geo, badge);
    });
    flush(g);
    const span = Math.min(
      ...faces.map(
        (F) =>
          F.reduce((v, k) => v.add(verts[k]!), new V()).length() / F.length,
      ),
    );
    const core = new THREE.Group();
    core.scale.setScalar(span * 0.88);
    g.add(core);
    if (chrono) {
      for (let h = 0; h < 3; h++) {
        const group = new THREE.Group();
        core.add(group);
        const rd = 0.96 - h * 0.195;
        band(new V(), zAxis, rd, 0.035, h === 1 ? bright : metal, 56);
        band(new V(), zAxis, rd - 0.067, 0.012, edge, 56);
        for (let i = 0; i < 32; i++) {
          const x = (tau * i) / 32;
          const angle = new V(Math.cos(x), Math.sin(x), 0);
          post(
            angle.clone().multiplyScalar(rd - 0.069),
            angle.clone().multiplyScalar(rd + (i % 4 === 0 ? 0.074 : 0.026)),
            0.015,
            bright,
          );
          if (i % 8 === 0) ball(angle.clone().multiplyScalar(rd), 0.06, gem);
        }
        flush(group);
        animate.push((t) =>
          group.rotation.set(
            h * 0.95 + 0.51 * t,
            h + 0.28 * t * (h === 1 ? -1 : 1),
            t * 0.41,
          ),
        );
      }
      for (let j = 0; j < 3; j++) {
        const axis = [new V(1, 0, 0), yAxis, zAxis][j]!;
        post(
          axis.clone().multiplyScalar(-0.5),
          axis.clone().multiplyScalar(0.5),
          0.026,
          bright,
        );
      }
      add(new THREE.IcosahedronGeometry(0.37, 0), gem);
    } else {
      const ring = (r: number, y: number, i: number, shift: number) =>
        new V(
          Math.cos(((i + shift) * tau) / 10) * r,
          y,
          Math.sin(((i + shift) * tau) / 10) * r,
        );
      const rows = [
        [0.03, -0.87, 0],
        [0.69, -0.08, 0.5],
        [0.7, 0.035, 0.5],
        [0.46, 0.5, 0],
        [0.19, 0.78, 0.5],
        [0, 0.86, 0],
      ];
      const triangles = [];
      for (let row = 0; row < rows.length - 1; row++)
        for (let j = 0; j < 10; j++) {
          function pt(k: number, i: number) {
            const [r, y, o] = rows[k]!;
            return ring(r!, y!, i, o!);
          }
          const a = pt(row, j),
            b = pt(row + 1, j),
            c = pt(row + 1, j + 1),
            d = pt(row, j + 1);
          for (const point of [a, b, c, a, c, d])
            triangles.push(...point.toArray());
        }
      const jewelGeo = new THREE.BufferGeometry();
      jewelGeo.setAttribute(
        "position",
        new THREE.Float32BufferAttribute(triangles, 3),
      );
      jewelGeo.computeVertexNormals();
      const ruby = rubyMaterial();
      const stone = new THREE.Mesh(jewelGeo, ruby);
      owned.push(jewelGeo, ruby);
      core.add(stone);
      band(new V(0, -0.025, 0), yAxis, 0.714, 0.026, metal, 40);
      for (let i = 0; i < 10; i++)
        ball(ring(0.71, -0.025, i, 0.5), 0.041, bright);
      if (!crimson)
        band(
          new V(),
          new V(0.65, 0.24, 0.26).normalize(),
          0.89,
          0.022,
          bright,
          52,
        );
    }
    flush(core);
    animate.push((t) =>
      core.rotation.set(0.31 + Math.sin(t * 0.5) * 0.32, t * 0.48, 0.2),
    );
    return g;
  }

  function rubyMaterial() {
    const m = new THREE.ShaderMaterial({
      uniforms: { beam: dir, intensity: energy },
      vertexShader: `
 varying vec3 p,eye,beamLocal;
 uniform vec3 beam;
 void main(){
   p=position;
   eye=normalize(transpose(mat3(modelViewMatrix))*vec3(0.,0.,1.));
   beamLocal=normalize(transpose(mat3(modelMatrix))*beam);
   gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);
 }`,
      fragmentShader: `
 varying vec3 p,eye,beamLocal;
 uniform float intensity;
 float glint(vec3 l){
  float a=max(0.,dot(l,normalize(beamLocal)));
  return intensity*(pow(a,54.)*5.+pow(a,7.)*.86)+pow(abs(dot(l,normalize(vec3(1.,.2,-.8)))),18.)*.84;
 }
 void main(){
   vec3 n=normalize(cross(dFdx(p),dFdy(p)));
   vec3 ray=refract(-eye,n,.585);
   float front=glint(reflect(-eye,n));
   vec3 pos=p-.012*n;
   vec3 color=vec3(.058,.001,.006);
   vec3 att=vec3(1.,.24,.42);
   for(int stepId=0;stepId<4;stepId++){
    float nearHit=10.;
    vec3 norm=vec3(0.,1.,0.);
    for(int u=0;u<10;u++){
     float angle=float(u)*.62831853;
     vec3 side=vec3(cos(angle),0.,sin(angle));
     for(int v=0;v<2;v++){
      vec3 nn=normalize(side+vec3(0.,v==0?-.813:.585,0.));
      float dist=(.66*length(nn.xz)-dot(nn,pos))/max(.0001,dot(nn,ray));
      if(dist>.002 && dist<nearHit){nearHit=dist;norm=nn;}
     }
    }
    if(nearHit>4.)break;
    pos+=ray*nearHit;
    att*=exp(-vec3(.65,3.9,1.9)*nearHit);
    ray=reflect(ray,norm);
    pos-=norm*.002;
    float fire=glint(ray);
    color+=att*(.07+fire*1.28+pow(abs(ray.y),7.)*.83);
   }
   gl_FragColor=vec4(color+vec3(1.,.56,.58)*front*.36+vec3(.14,.03,.06)*pow(1.-max(0.,dot(n,eye)),3.),1.);
   #include <tonemapping_fragment>
   #include <colorspace_fragment>
 }`,
    });
    return m;
  }

  function projection(id: number, owned: Disposable[]) {
    if (!hasDomCanvas()) {
      const m = new THREE.ShaderMaterial();
      owned.push(m);
      return m;
    }
    const atlas = document.createElement("canvas");
    atlas.width = 1280;
    atlas.height = 1600;
    const pen = atlas.getContext("2d")!;
    pen.scale(2, 2);
    for (let n = 1; n <= 20; n++) {
      const x = ((n - 1) % 4) * 160 + 80,
        y = Math.floor((n - 1) / 4) * 160 + 80;
      pen.save();
      if (n === 20)
        drawD20CrestIcon(pen, "astrolabe-star", x, y, {
          fill: "#fff",
          stroke: null,
          strokeW: 0,
          scale: 0.99,
          accentFill: "#fff",
        });
      else {
        pen.fillStyle = "white";
        pen.textAlign = "center";
        pen.textBaseline = "middle";
        pen.font = "700 " + (n >= 10 ? 60 : 66) + "px Georgia, serif";
        pen.fillText(String(n), x, y + 2);
        if (n === 6 || n === 9) pen.fillRect(x - 13, y + 34, 26, 4);
      }
      pen.restore();
    }
    const tex = new THREE.CanvasTexture(atlas);
    tex.anisotropy = 4;
    const mat = new THREE.ShaderMaterial({
      uniforms: {
        marks: { value: tex },
        clockT: time,
        hue: { value: new THREE.Color(id === 5 ? 0xaa83ff : 0x32e2ff) },
      },
      transparent: true,
      depthWrite: false,
      vertexShader: `varying vec2 st;varying float front;
 void main(){st=uv;front=(normalMatrix*normal).z/length(normalMatrix*normal);
 vec3 v=position;
 gl_Position=projectionMatrix*modelViewMatrix*vec4(v,1.);}`,
      fragmentShader: `uniform sampler2D marks;uniform float clockT;uniform vec3 hue;
 varying vec2 st; varying float front;
 void main(){
  float angle=smoothstep(.18,.58,front);
  if(angle<.01)discard;
  vec2 pix=vec2(1./1280.,1./1600.);
  vec2 local=fract(st*vec2(4.,5.))-.5;
  float body=texture2D(marks,st).a;
  float rim=body,halo=body;
  for(int i=0;i<10;i++){
   float a=float(i)*.6283185;
   vec2 dir=pix*vec2(cos(a),sin(a));
   rim=max(rim,texture2D(marks,st+dir*4.1).a);
   halo+=texture2D(marks,st+dir*10.).a+texture2D(marks,st+dir*21.).a*.55;
  }
  float beam=pow(max(0.,cos(local.y*10.-clockT*2.7)),11.);
  float grid=.87+.13*sin(local.y*233.+clockT*4.);
  float soft=exp(-dot(local,local)*15.);
  float pulse=.76+.24*sin(clockT*2.2+st.x*28.);
  float bloom=clamp(.064*halo+.5*soft,0.,1.)*pulse;
  vec3 glow=mix(vec3(.014,.021,.06),hue,bloom);
  vec3 c=mix(glow,vec3(.006,.008,.035),rim);
  c=mix(c,(mix(hue,vec3(1.),.73)+beam*.41)*grid,body);
  float alpha=max(.98*rim,max(body,soft*(.48+.12*beam)+.17*bloom));
  gl_FragColor=vec4(c,alpha*angle);
  #include <colorspace_fragment>
 }`,
    });
    owned.push(tex, mat);
    return mat;
  }

  return { animate, shake, chassis, reacted };
}
export async function createCosmeticDiceTileSubject(
  spec: CosmeticDice3DSpec,
): Promise<Model3DSubject> {
  const built = buildDice3DAssembly(spec, {
    includeD6: true,
    includeCoin: true,
    includePolyhedralSet: true,
    d20Radius: 0.74,
    d6HalfSize: 0.33,
    coinRadius: 0.38,
    includeLights: true,
    fastTabletop: true,
  });

  try {
    await built.ready;
  } catch (error) {
    built.dispose();
    throw error;
  }
  const root = new THREE.Group();

  const d20Pivot = new THREE.Group();
  d20Pivot.position.set(0, 0.28, -0.16);
  d20Pivot.quaternion.copy(built.heroD20Quat);
  d20Pivot.add(built.d20);
  root.add(d20Pivot);

  const d12Pivot = new THREE.Group();
  d12Pivot.position.set(-1.26, 0.24, -0.36);
  d12Pivot.rotation.set(0.34, 0.48, -0.14);
  if (built.d12) d12Pivot.add(built.d12);
  root.add(d12Pivot);

  const d10Pivot = new THREE.Group();
  d10Pivot.position.set(1.24, 0.24, -0.34);
  d10Pivot.rotation.set(0.26, -0.52, 0.14);
  if (built.d10) d10Pivot.add(built.d10);
  root.add(d10Pivot);

  const d8Pivot = new THREE.Group();
  d8Pivot.position.set(-1.18, -0.58, 0.2);
  d8Pivot.rotation.set(0.28, 0.44, -0.18);
  if (built.d8) d8Pivot.add(built.d8);
  root.add(d8Pivot);

  const d6Pivot = new THREE.Group();
  d6Pivot.position.set(1.16, -0.44, 0.24);
  d6Pivot.rotation.set(0.22, -0.35, 0.14);
  if (built.d6) d6Pivot.add(built.d6);
  root.add(d6Pivot);

  const d4Pivot = new THREE.Group();
  d4Pivot.position.set(-0.42, -0.66, 0.56);
  d4Pivot.rotation.set(0.22, 0.38, -0.12);
  if (built.d4) d4Pivot.add(built.d4);
  root.add(d4Pivot);

  const coinPivot = new THREE.Group();
  coinPivot.position.set(0.46, -0.66, 0.62);
  if (built.coin) {
    built.coin.rotation.set(1.22, -0.22, 0.05);
    coinPivot.add(built.coin);
  }
  root.add(coinPivot);

  return {
    object: root,
    exposure: 1.15,
    configureCamera: (camera, w, h) => {
      camera.fov = 34;
      camera.aspect = w / Math.max(h, 1);
      camera.updateProjectionMatrix();
      camera.position.set(0, 1.35, 6.75);
      camera.lookAt(0, -0.14, 0);
    },
    update: (elapsedSec) => {
      built.animate(elapsedSec, d20Pivot.quaternion, d6Pivot.quaternion);
    },
    dispose: () => {
      built.dispose();
    },
  };
}
