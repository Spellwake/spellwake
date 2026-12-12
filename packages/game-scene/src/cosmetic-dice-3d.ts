import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { mergeGeometries } from "three/addons/utils/BufferGeometryUtils.js";
import { sharedWebGLStudio, type Model3DSubject } from "@spellwake/stage-3d";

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
  | "ivory"
  | "slate"
  | "marble"
  | "onyx"
  | "moonstone"
  | "labradorite"
  | "glass";

type CoinPattern = "none" | "ember" | "nebula" | "labradorite" | "ivory" | "marble" | "onyx";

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
  /** Preview swatch palette for fast 2D gallery tiles */
  tilePalette: {
    body: string;
    highlight: string;
    shadow: string;
    ink: string;
    accent: string;
  };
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
    tilePalette: {
      body: "#ece2ce",
      highlight: "#fff9ec",
      shadow: "#b5a488",
      ink: "#3a2a1c",
      accent: "#c9a560",
    },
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
    tilePalette: {
      body: "#252e3d",
      highlight: "#3b475c",
      shadow: "#121720",
      ink: "#e8c888",
      accent: "#d4b36a",
    },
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
    subtitle: "Smoked slate-stone beveled dice with V-carved antique-brass numerals and amber spark 20",
    category: "Patreon Tier I",
    price: "Patreon Tier I",
    badge: "Patreon Tier I",
    glowHex: "#f2a944",
    archetype: "solid",
    tilePalette: {
      body: "#1b243b",
      highlight: "#334266",
      shadow: "#0e1320",
      ink: "#e2be78",
      accent: "#f2a944",
    },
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
    subtitle: "Translucent twilight-teal Moonstone dice with ice-blue adularescent schiller and sterling inlay",
    category: "Patreon Tier II",
    price: "Patreon Tier II",
    badge: "Patreon Tier II",
    glowHex: "#54d4ff",
    archetype: "moonstone",
    tilePalette: {
      body: "#2e5d74",
      highlight: "#6be4ff",
      shadow: "#142c3b",
      ink: "#e8f4ff",
      accent: "#7ce6ff",
    },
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
    subtitle: "Borosilicate sapphire resin dice refracting a bottled spell-flame orb and starlight flakes",
    category: "Patreon Tier III",
    price: "Patreon Tier III",
    badge: "Patreon Tier III",
    glowHex: "#44b8ff",
    archetype: "liquid-core",
    tilePalette: {
      body: "#123478",
      highlight: "#42d4ff",
      shadow: "#081436",
      ink: "#f2d68a",
      accent: "#5ef6ff",
    },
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
    subtitle: "Hollow platinum and champagne-gold cages housing 3 counter-rotating astrolabe rings and amethyst core",
    category: "Patreon Tier IV",
    price: "Patreon Tier IV",
    badge: "Patreon Tier IV",
    glowHex: "#b45aff",
    archetype: "astrolabe-cage",
    tilePalette: {
      body: "#20153a",
      highlight: "#dce8ff",
      shadow: "#0e091b",
      ink: "#e8c987",
      accent: "#b45aff",
    },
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
    subtitle: "Cast 24k gold and obsidian hollow relic cages cradling faceted pigeon-blood ruby and ember heart",
    category: "Patreon Tier V",
    price: "Patreon Tier V",
    badge: "Patreon Tier V",
    glowHex: "#e61938",
    archetype: "filigree-cage",
    tilePalette: {
      body: "#22060d",
      highlight: "#dfb256",
      shadow: "#120306",
      ink: "#ffe298",
      accent: "#e61938",
    },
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
    subtitle: "Volcanic obsidian-basalt dice with glowing molten amber recessed numerals",
    category: "Store",
    price: "$1.99",
    badge: "Store",
    glowHex: "#ff5c1a",
    archetype: "solid",
    tilePalette: {
      body: "#19161a",
      highlight: "#3a2520",
      shadow: "#0c090c",
      ink: "#ff9e3d",
      accent: "#ff5c1a",
    },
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
    tilePalette: {
      body: "#f2efe9",
      highlight: "#ffffff",
      shadow: "#c6beb2",
      ink: "#c99e42",
      accent: "#e2be6c",
    },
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
    tilePalette: {
      body: "#121318",
      highlight: "#2b2c36",
      shadow: "#07080b",
      ink: "#e8c46c",
      accent: "#d4b36a",
    },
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
    subtitle: "CNC-machined brushed antique brass bevels framing midnight-indigo cloisonne enamel faces",
    category: "Store",
    price: "$2.49",
    badge: "Store",
    glowHex: "#d7b77c",
    archetype: "solid",
    tilePalette: {
      body: "#14203e",
      highlight: "#263c72",
      shadow: "#0a1124",
      ink: "#f2d488",
      accent: "#d7b77c",
    },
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
    subtitle: "Smoky mineral stone with facet-selective peacock-teal and amber labradorescence",
    category: "Store",
    price: "$2.99",
    badge: "Store",
    glowHex: "#10d4ba",
    archetype: "labradorite",
    tilePalette: {
      body: "#1b2028",
      highlight: "#10d4ba",
      shadow: "#0c0f14",
      ink: "#f7d98e",
      accent: "#18e6cc",
    },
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
    subtitle: "Milky-opalite feldspar stone with silky ice-blue adularescent schiller",
    category: "Store",
    price: "$2.99",
    badge: "Store",
    glowHex: "#4ec2ff",
    archetype: "moonstone",
    tilePalette: {
      body: "#92a9c4",
      highlight: "#d6f0ff",
      shadow: "#4e6888",
      ink: "#1b2840",
      accent: "#4ec2ff",
    },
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
    subtitle: "Smoky quartz prism dice shifting across emerald, cyan, violet, and rose-gold",
    category: "Store",
    price: "$3.49",
    badge: "Store",
    glowHex: "#62e8cc",
    archetype: "dichroic",
    tilePalette: {
      body: "#3a3860",
      highlight: "#62e8cc",
      shadow: "#1e1a36",
      ink: "#f6fbff",
      accent: "#d668b8",
    },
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
    subtitle: "Deep liquid-core resin refracting swirling starlight glitter flakes and aurora ribbons",
    category: "Store",
    price: "$3.49",
    badge: "Store",
    glowHex: "#2cc8ff",
    archetype: "liquid-core",
    tilePalette: {
      body: "#0c3478",
      highlight: "#2cc8ff",
      shadow: "#061638",
      ink: "#f2f8ff",
      accent: "#ffd872",
    },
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
    subtitle: "Clear smoked glass dice housing an upright flickering 3D elemental flame and embers",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#ff5a14",
    archetype: "living-flame",
    tilePalette: {
      body: "#3d1b12",
      highlight: "#ff9e36",
      shadow: "#1a0a06",
      ink: "#ffd478",
      accent: "#ff5a14",
    },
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
    subtitle: "Open-frame hollow metal filigree cage enclosing a counter-spinning jewel core",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#e61938",
    archetype: "filigree-cage",
    tilePalette: {
      body: "#4a0a16",
      highlight: "#dcb977",
      shadow: "#1e040a",
      ink: "#f7deab",
      accent: "#e61938",
    },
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
    subtitle: "Hollow gunmetal and bronze mechanical cage with 3 counter-rotating gyroscope rings",
    category: "Store",
    price: "$4.99",
    badge: "Store",
    glowHex: "#46b8ff",
    archetype: "astrolabe-cage",
    tilePalette: {
      body: "#202734",
      highlight: "#e0be78",
      shadow: "#10141c",
      ink: "#f0d088",
      accent: "#46b8ff",
    },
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
  "store-dice-hollow-filigree-cage-ruby": "e0000005-0001-4000-8000-000000000047",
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
    Object.entries(STORE_DICE_CANONICAL_IDS).map(([specId, uuid]) => [uuid, specId]),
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
// 2. DETERMINISTIC PRNG, CANONICAL SPELLWAKE LOGO, & SOBEL NORMAL GENERATOR
// =============================================================================

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const CANONICAL_UPPER_RIGHT_PATH =
  "M35.7 4.3 C32.5 9.3 30.8 12.5 31.6 17 C31.7 22.1 37.8 25.3 44 28.7 C50.4 31.9 52.8 34.3 51.8 40.1 C51.4 46.4 46.2 51.5 37.5 56.7 C41.2 51.9 43.6 46.7 41.3 41.7 C39.7 38.3 35.8 36.3 29.8 33.2 C23.9 29.7 20.2 26.2 20.3 20.8 C20.2 14.5 25.5 10 35.7 4.3 Z";
const CANONICAL_LOWER_LEFT_PATH =
  "M18.1 16.9 C12.9 21.3 5.8 28.2 6.1 34 C6.1 40.6 13.4 43.4 20.5 46.8 C27.1 50.3 29.4 53.5 22.2 65.1 C29.7 61 36.7 55.8 36.2 48.4 C35.8 42.3 30 39.9 23.4 36 C14.7 30.9 12.4 26.8 18.1 16.9 Z";

function drawSpellwakeLogoVector(
  ctx: CanvasRenderingContext2D,
  cx: number,
  cy: number,
  scale: number,
  fill: string | null,
  stroke?: string | null,
  strokeW = 0,
): void {
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.translate(-30, -35);
  const upper = new Path2D(CANONICAL_UPPER_RIGHT_PATH);
  const lower = new Path2D(CANONICAL_LOWER_LEFT_PATH);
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
  return typeof document !== "undefined" && typeof document.createElement === "function";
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

type CoinFaceTextureSet = {
  map: THREE.CanvasTexture;
  normalMap: THREE.CanvasTexture;
  metalnessMap: THREE.CanvasTexture;
  roughnessMap: THREE.CanvasTexture;
};

const d20AtlasCache = new RefCountedTextureCache<DiceAtlasSet>(6);
const d6AtlasCache = new RefCountedTextureCache<DiceAtlasSet>(6);
const reedNormalCache = new RefCountedTextureCache<THREE.CanvasTexture>(1);
const coinFaceCache = new RefCountedTextureCache<CoinFaceTextureSet>(12);

function disposeDiceAtlasSet(set: DiceAtlasSet): void {
  set.map.dispose();
  set.normalMap.dispose();
  set.roughnessMap.dispose();
  set.metalnessMap.dispose();
  set.transmissionMap.dispose();
}

function disposeCoinFaceTextureSet(set: CoinFaceTextureSet): void {
  set.map.dispose();
  set.normalMap.dispose();
  set.metalnessMap.dispose();
  set.roughnessMap.dispose();
}

sharedWebGLStudio.onContextRestored(() => {
  d20AtlasCache.clear();
  d6AtlasCache.clear();
  reedNormalCache.clear();
  coinFaceCache.clear();
});

function makeCanvasTexture(
  canvasEl: HTMLCanvasElement,
  isColor = true,
): THREE.CanvasTexture {
  const tex = new THREE.CanvasTexture(canvasEl);
  tex.colorSpace = isColor ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  tex.anisotropy = 8;
  tex.needsUpdate = true;
  return tex;
}

// =============================================================================
// 3. 20-FACE CRESTS & 5-CHANNEL PBR ATLAS GENERATORS (D20 4x5, D6 3x2)
// =============================================================================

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

type DiceAtlasSet = {
  map: THREE.CanvasTexture;
  normalMap: THREE.CanvasTexture;
  roughnessMap: THREE.CanvasTexture;
  metalnessMap: THREE.CanvasTexture;
  transmissionMap: THREE.CanvasTexture;
};

function paintSurfacePattern(
  cCtx: CanvasRenderingContext2D,
  rCtx: CanvasRenderingContext2D,
  W: number,
  H: number,
  style: SurfaceStyle,
  baseR: number,
  seed: number,
): void {
  const rand = mulberry32(seed);
  if (style === "ivory") {
    for (let i = 0; i < 360; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const r = 18 + rand() * 70;
      const g = cCtx.createRadialGradient(x, y, 2, x, y, r);
      const warm =
        rand() > 0.5 ? "rgba(210,188,154,0.08)" : "rgba(255,250,238,0.08)";
      g.addColorStop(0, warm);
      g.addColorStop(1, "rgba(210,188,154,0)");
      cCtx.fillStyle = g;
      cCtx.fillRect(x - r, y - r, r * 2, r * 2);
    }
    cCtx.strokeStyle = "rgba(176, 150, 114, 0.11)";
    cCtx.lineWidth = 1.1;
    for (let i = 0; i < 160; i++) {
      cCtx.beginPath();
      const sx = rand() * W;
      const sy = rand() * H;
      cCtx.moveTo(sx, sy);
      cCtx.bezierCurveTo(
        sx + (rand() - 0.5) * 90,
        sy + (rand() - 0.5) * 60,
        sx + (rand() - 0.5) * 90,
        sy + (rand() - 0.5) * 60,
        sx + (rand() - 0.5) * 140,
        sy + (rand() - 0.5) * 80,
      );
      cCtx.stroke();
    }
  } else if (style === "marble") {
    for (let i = 0; i < 240; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const r = 24 + rand() * 88;
      const g = cCtx.createRadialGradient(x, y, 2, x, y, r);
      g.addColorStop(0, rand() > 0.5 ? "rgba(182,176,168,0.12)" : "rgba(255,255,255,0.12)");
      g.addColorStop(1, "rgba(182,176,168,0)");
      cCtx.fillStyle = g;
      cCtx.fillRect(x - r, y - r, r * 2, r * 2);
    }
    for (let i = 0; i < 150; i++) {
      cCtx.strokeStyle =
        rand() > 0.25 ? "rgba(130, 126, 122, 0.24)" : "rgba(202, 168, 92, 0.28)";
      cCtx.lineWidth = 0.8 + rand() * 2.4;
      cCtx.beginPath();
      let sx = rand() * W;
      let sy = rand() * H;
      cCtx.moveTo(sx, sy);
      for (let s = 0; s < 5; s++) {
        sx += (rand() - 0.35) * 95;
        sy += (rand() - 0.45) * 65;
        cCtx.lineTo(sx, sy);
      }
      cCtx.stroke();
    }
  } else if (style === "onyx") {
    for (let i = 0; i < 220; i++) {
      const x = rand() * W;
      const y = rand() * H;
      cCtx.fillStyle = rand() > 0.5 ? "rgba(38,40,52,0.16)" : "rgba(4,5,8,0.22)";
      cCtx.beginPath();
      cCtx.ellipse(x, y, 22 + rand() * 76, 8 + rand() * 22, rand() * Math.PI, 0, Math.PI * 2);
      cCtx.fill();
    }
    for (let i = 0; i < 120; i++) {
      cCtx.strokeStyle =
        rand() > 0.35 ? "rgba(218, 180, 96, 0.32)" : "rgba(92, 86, 78, 0.24)";
      cCtx.lineWidth = 0.7 + rand() * 1.9;
      cCtx.beginPath();
      let sx = rand() * W;
      let sy = rand() * H;
      cCtx.moveTo(sx, sy);
      for (let s = 0; s < 5; s++) {
        sx += (rand() - 0.35) * 95;
        sy += (rand() - 0.45) * 65;
        cCtx.lineTo(sx, sy);
      }
      cCtx.stroke();
    }
  } else if (style === "slate") {
    for (let i = 0; i < 420; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const rx = 25 + rand() * 85;
      const ry = 8 + rand() * 24;
      cCtx.fillStyle =
        rand() > 0.5 ? "rgba(44,54,72,0.12)" : "rgba(9,12,18,0.14)";
      cCtx.beginPath();
      cCtx.ellipse(x, y, rx, ry, (rand() - 0.5) * 0.4, 0, Math.PI * 2);
      cCtx.fill();
    }
    for (let i = 0; i < 300; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const r = 6 + rand() * 26;
      const v = Math.max(0, Math.min(255, baseR + Math.round((rand() - 0.5) * 28)));
      rCtx.fillStyle = `rgba(${v},${v},${v},0.25)`;
      rCtx.beginPath();
      rCtx.arc(x, y, r, 0, Math.PI * 2);
      rCtx.fill();
    }
  } else if (style === "moonstone") {
    for (let i = 0; i < 280; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const rx = 30 + rand() * 90;
      const ry = 14 + rand() * 44;
      cCtx.fillStyle =
        rand() > 0.45 ? "rgba(255,255,255,0.10)" : "rgba(170,210,248,0.09)";
      cCtx.beginPath();
      cCtx.ellipse(x, y, rx, ry, rand() * Math.PI, 0, Math.PI * 2);
      cCtx.fill();
    }
  } else if (style === "labradorite") {
    for (let i = 0; i < 360; i++) {
      const x = rand() * W;
      const y = rand() * H;
      const len = 35 + rand() * 110;
      const ang = -0.45 + (rand() - 0.5) * 0.25;
      cCtx.strokeStyle =
        rand() > 0.4 ? "rgba(10,12,16,0.34)" : "rgba(62,78,94,0.18)";
      cCtx.lineWidth = 0.8 + rand() * 2.2;
      cCtx.beginPath();
      cCtx.moveTo(x, y);
      cCtx.lineTo(x + Math.cos(ang) * len, y + Math.sin(ang) * len);
      cCtx.stroke();
    }
  }
}

function createD20AtlasSet(cfg: DiceAtlasConfig): DiceAtlasSet {
  const cols = 4;
  const rows = 5;
  const cellW = 256;
  const cellH = 256;
  const W = cols * cellW;
  const H = rows * cellH;

  const colorC = document.createElement("canvas");
  colorC.width = W;
  colorC.height = H;
  const cCtx = colorC.getContext("2d")!;

  const heightC = document.createElement("canvas");
  heightC.width = W;
  heightC.height = H;
  const hCtx = heightC.getContext("2d", { willReadFrequently: true })!;

  const roughC = document.createElement("canvas");
  roughC.width = W;
  roughC.height = H;
  const rCtx = roughC.getContext("2d")!;

  const metalC = document.createElement("canvas");
  metalC.width = W;
  metalC.height = H;
  const mCtx = metalC.getContext("2d")!;

  const transC = document.createElement("canvas");
  transC.width = W;
  transC.height = H;
  const tCtx = transC.getContext("2d")!;

  cCtx.fillStyle = cfg.baseColor;
  cCtx.fillRect(0, 0, W, H);
  hCtx.fillStyle = "#ffffff";
  hCtx.fillRect(0, 0, W, H);

  const baseR = Math.round(cfg.baseRoughness * 255);
  rCtx.fillStyle = `rgb(${baseR},${baseR},${baseR})`;
  rCtx.fillRect(0, 0, W, H);

  const baseM = Math.round((cfg.baseMetalness || 0) * 255);
  mCtx.fillStyle = `rgb(${baseM},${baseM},${baseM})`;
  mCtx.fillRect(0, 0, W, H);

  const baseT = Math.round((cfg.baseTransmission ?? 1) * 255);
  tCtx.fillStyle = `rgb(${baseT},${baseT},${baseT})`;
  tCtx.fillRect(0, 0, W, H);

  paintSurfacePattern(cCtx, rCtx, W, H, cfg.surfaceStyle, baseR, cfg.seed);

  const inkR = Math.round((cfg.inkRoughness ?? 0.26) * 255);
  const inkM = Math.round((cfg.inkMetalness ?? 0.75) * 255);
  const inkT = Math.round((cfg.inkTransmission ?? 0.0) * 255);

  for (let faceIdx = 0; faceIdx < 20; faceIdx++) {
    const num = faceIdx + 1;
    const col = faceIdx % cols;
    const row = Math.floor(faceIdx / cols);
    const cx = col * cellW + cellW * 0.5;
    const cy = row * cellH + cellH * 0.55;

    // Face border patina is rendered per-polyhedron as true shape-matched 3D inset
    // frames (triangles on d20/d8/d4, pentagons on d12, kites on d10) so non-triangular
    // dice never inherit a mismatched triangle from this shared 20-face number atlas.

    const label = String(num);
    const fontSize = num >= 10 ? 64 : 70;
    const fontStr = `700 ${fontSize}px Georgia, "Palatino Linotype", serif`;

    const drawGlyph = (
      ctx: CanvasRenderingContext2D,
      fill: string | null,
      stroke: string | null = null,
      strokeW = 0,
      blur = 0,
      useAccent = false,
    ): void => {
      ctx.save();
      if (num === 20 && cfg.face20Emblem) {
        const iconY = row * cellH + cellH * 0.58;
        drawD20CrestIcon(ctx, cfg.face20Emblem, cx, iconY, {
          fill,
          stroke,
          strokeW,
          blur,
          scale: cfg.face20Scale ?? 1.0,
          accentFill: useAccent ? (cfg.face20Accent ?? null) : null,
        });
        ctx.restore();
        return;
      }
      ctx.font = fontStr;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      if (stroke && strokeW > 0) {
        ctx.strokeStyle = stroke;
        ctx.lineWidth = strokeW;
        ctx.lineJoin = "round";
        ctx.strokeText(label, cx, cy);
      }
      if (fill) {
        ctx.fillStyle = fill;
        ctx.fillText(label, cx, cy);
      }
      if (num === 6 || num === 9) {
        const barW = 28;
        const barH = 5.5;
        const barY = cy + 38;
        if (stroke && strokeW > 0) {
          ctx.strokeStyle = stroke;
          ctx.lineWidth = strokeW;
          ctx.lineJoin = "round";
          ctx.strokeRect(cx - barW / 2, barY, barW, barH);
        }
        if (fill) {
          ctx.fillStyle = fill;
          ctx.fillRect(cx - barW / 2, barY, barW, barH);
        }
      }
      ctx.restore();
    };

    // Stepped bevel height ramp (avoids 40x per-glyph CPU ctx.filter Gaussian blurs
    // on the 1024x1280 willReadFrequently canvas while giving Sobel a smooth chamfer).
    drawGlyph(hCtx, null, "#d8d8d8", 12, 0, false);
    drawGlyph(hCtx, "#9c9c9c", "#9c9c9c", 7.5, 0, false);
    drawGlyph(hCtx, "#202020", "#454545", 2.5, 0, false);

    if (cfg.inkOutline) {
      cCtx.save();
      cCtx.globalAlpha = 0.5;
      drawGlyph(cCtx, null, cfg.inkOutline, 8.5, 0, false);
      cCtx.restore();
      drawGlyph(cCtx, null, cfg.inkOutline, 5.5, 0, false);
    }
    drawGlyph(cCtx, cfg.inkColor, cfg.inkRim ?? cfg.inkColor, 1.8, 0, true);

    drawGlyph(rCtx, `rgb(${inkR},${inkR},${inkR})`, `rgb(${inkR},${inkR},${inkR})`, 3, 0, false);
    drawGlyph(mCtx, `rgb(${inkM},${inkM},${inkM})`, `rgb(${inkM},${inkM},${inkM})`, 3, 0, false);
    drawGlyph(tCtx, `rgb(${inkT},${inkT},${inkT})`, `rgb(${inkT},${inkT},${inkT})`, 4.5, 0, false);
  }

  return {
    map: makeCanvasTexture(colorC, true),
    normalMap: heightCanvasToNormalTexture(heightC, cfg.normalStrength ?? 4.8),
    roughnessMap: makeCanvasTexture(roughC, false),
    metalnessMap: makeCanvasTexture(metalC, false),
    transmissionMap: makeCanvasTexture(transC, false),
  };
}

function createD6AtlasSet(cfg: DiceAtlasConfig): DiceAtlasSet {
  const cols = 3;
  const rows = 2;
  const cellW = 256;
  const cellH = 256;
  const W = cols * cellW;
  const H = rows * cellH;

  const colorC = document.createElement("canvas");
  colorC.width = W;
  colorC.height = H;
  const cCtx = colorC.getContext("2d")!;

  const heightC = document.createElement("canvas");
  heightC.width = W;
  heightC.height = H;
  const hCtx = heightC.getContext("2d", { willReadFrequently: true })!;

  const roughC = document.createElement("canvas");
  roughC.width = W;
  roughC.height = H;
  const rCtx = roughC.getContext("2d")!;

  const metalC = document.createElement("canvas");
  metalC.width = W;
  metalC.height = H;
  const mCtx = metalC.getContext("2d")!;

  const transC = document.createElement("canvas");
  transC.width = W;
  transC.height = H;
  const tCtx = transC.getContext("2d")!;

  cCtx.fillStyle = cfg.baseColor;
  cCtx.fillRect(0, 0, W, H);
  hCtx.fillStyle = "#ffffff";
  hCtx.fillRect(0, 0, W, H);

  const baseR = Math.round(cfg.baseRoughness * 255);
  rCtx.fillStyle = `rgb(${baseR},${baseR},${baseR})`;
  rCtx.fillRect(0, 0, W, H);

  const baseM = Math.round((cfg.baseMetalness || 0) * 255);
  mCtx.fillStyle = `rgb(${baseM},${baseM},${baseM})`;
  mCtx.fillRect(0, 0, W, H);

  const baseT = Math.round((cfg.baseTransmission ?? 1) * 255);
  tCtx.fillStyle = `rgb(${baseT},${baseT},${baseT})`;
  tCtx.fillRect(0, 0, W, H);

  paintSurfacePattern(cCtx, rCtx, W, H, cfg.surfaceStyle, baseR, cfg.seed + 77);

  const pipLayouts: readonly (readonly (readonly [number, number])[])[] = [
    [[0, 0]],
    [[-0.25, -0.25], [0.25, 0.25]],
    [[-0.25, -0.25], [0, 0], [0.25, 0.25]],
    [[-0.25, -0.25], [0.25, -0.25], [-0.25, 0.25], [0.25, 0.25]],
    [[-0.25, -0.25], [0.25, -0.25], [0, 0], [-0.25, 0.25], [0.25, 0.25]],
    [[-0.25, -0.27], [0.25, -0.27], [-0.25, 0], [0.25, 0], [-0.25, 0.27], [0.25, 0.27]],
  ];

  const inkR = Math.round((cfg.inkRoughness ?? 0.25) * 255);
  const inkM = Math.round((cfg.inkMetalness ?? 0.78) * 255);
  const inkT = Math.round((cfg.inkTransmission ?? 0.0) * 255);

  for (let f = 0; f < 6; f++) {
    const col = f % cols;
    const row = Math.floor(f / cols);
    const cx = col * cellW + cellW * 0.5;
    const cy = row * cellH + cellH * 0.5;

    if (cfg.borderPatina) {
      const pad = cellW * 0.12;
      cCtx.save();
      cCtx.strokeStyle = cfg.borderPatina;
      cCtx.lineWidth = 2.4;
      cCtx.strokeRect(col * cellW + pad, row * cellH + pad, cellW - pad * 2, cellH - pad * 2);
      cCtx.restore();
    }

    const pips = pipLayouts[f]!;
    for (const [px, py] of pips) {
      const x = cx + px * cellW;
      const y = cy + py * cellH;
      const rad = f === 0 ? 27 : 20.5;

      const hg = hCtx.createRadialGradient(x, y, 2, x, y, rad + 5);
      hg.addColorStop(0, "#101010");
      hg.addColorStop(0.68, "#4c4c4c");
      hg.addColorStop(0.92, "#cfcfcf");
      hg.addColorStop(1, "#ffffff");
      hCtx.fillStyle = hg;
      hCtx.beginPath();
      hCtx.arc(x, y, rad + 5, 0, Math.PI * 2);
      hCtx.fill();

      if (cfg.inkOutline) {
        cCtx.fillStyle = cfg.inkOutline;
        cCtx.beginPath();
        cCtx.arc(x, y, rad + 3, 0, Math.PI * 2);
        cCtx.fill();
      }
      cCtx.fillStyle = cfg.inkColor;
      cCtx.beginPath();
      cCtx.arc(x, y, rad, 0, Math.PI * 2);
      cCtx.fill();

      if (f === 0) {
        cCtx.strokeStyle = cfg.inkColor;
        cCtx.lineWidth = 3.0;
        cCtx.beginPath();
        cCtx.arc(x, y, rad + 12, 0, Math.PI * 2);
        cCtx.stroke();
      }

      rCtx.fillStyle = `rgb(${inkR},${inkR},${inkR})`;
      rCtx.beginPath();
      rCtx.arc(x, y, rad + 1, 0, Math.PI * 2);
      rCtx.fill();

      mCtx.fillStyle = `rgb(${inkM},${inkM},${inkM})`;
      mCtx.beginPath();
      mCtx.arc(x, y, rad + 1, 0, Math.PI * 2);
      mCtx.fill();

      tCtx.fillStyle = `rgb(${inkT},${inkT},${inkT})`;
      tCtx.beginPath();
      tCtx.arc(x, y, rad + 2, 0, Math.PI * 2);
      tCtx.fill();
    }
  }

  return {
    map: makeCanvasTexture(colorC, true),
    normalMap: heightCanvasToNormalTexture(heightC, cfg.normalStrength ?? 5.2),
    roughnessMap: makeCanvasTexture(roughC, false),
    metalnessMap: makeCanvasTexture(metalC, false),
    transmissionMap: makeCanvasTexture(transC, false),
  };
}

// =============================================================================
// 4. ICOSAHEDRON TOPOLOGY & TRUE CHAMFERED/BEVELED D20 / D6 / D2 COIN GEOMETRY
// =============================================================================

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
    [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
    [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
    [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
    [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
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

function computeD20HeroQuaternion(topo: IcosahedronTopology): THREE.Quaternion {
  const fIdx = topo.faceNumbers.indexOf(20);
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

  const targetN = new THREE.Vector3(-0.11, 0.14, 0.984).normalize();
  const worldUp = new THREE.Vector3(0, 1, 0);
  const targetR = new THREE.Vector3().crossVectors(worldUp, targetN).normalize();
  const targetU = new THREE.Vector3().crossVectors(targetN, targetR).normalize();
  const mTarget = new THREE.Matrix4().makeBasis(targetR, targetU, targetN);

  const mRot = new THREE.Matrix4().multiplyMatrices(
    mTarget,
    mLocal.clone().transpose(),
  );
  return new THREE.Quaternion().setFromRotationMatrix(mRot);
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
        edgeMap.set(key, { u: Math.min(u, v), v: Math.max(u, v), faces: [fIdx] });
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
  const geo = new THREE.CylinderGeometry(coinR, coinR, coinThick, radialSegs, 1, false);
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

// =============================================================================
// 5. CUSTOM GLSL OPTICAL SHADERS (MOONSTONE, LABRADORITE, DICHROIC, RUBY)
// =============================================================================

function applyMoonstoneAdularescenceShader(mat: THREE.MeshPhysicalMaterial): void {
  mat.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec3 vObjPos;
        varying vec3 vObjNormal;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;
        varying vec3 vObjView;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
        vObjPos = position;
        vObjNormal = normalize(normal);
        vec4 wp = modelMatrix * vec4(transformed, 1.0);
        vWorldPos = wp.xyz;
        vWorldNorm = normalize(mat3(modelMatrix) * normal);
        vec3 vw = normalize(cameraPosition - wp.xyz);
        vObjView = normalize(transpose(mat3(modelMatrix)) * vw);`,
      );

    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec3 vObjPos;
        varying vec3 vObjNormal;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;
        varying vec3 vObjView;

        float msHash(vec3 p) {
          p = fract(p * 0.3183099 + 0.1);
          p *= 17.0;
          return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
        }
        float msNoise(vec3 x) {
          vec3 i = floor(x);
          vec3 f = fract(x);
          f = f * f * (3.0 - 2.0 * f);
          return mix(
            mix(mix(msHash(i + vec3(0,0,0)), msHash(i + vec3(1,0,0)), f.x),
                mix(msHash(i + vec3(0,1,0)), msHash(i + vec3(1,1,0)), f.x), f.y),
            mix(mix(msHash(i + vec3(0,0,1)), msHash(i + vec3(1,0,1)), f.x),
                mix(msHash(i + vec3(0,1,1)), msHash(i + vec3(1,1,1)), f.x), f.y), f.z);
        }`,
      )
      .replace(
        "#include <emissivemap_fragment>",
        `#include <emissivemap_fragment>
        vec3 Vw = normalize(cameraPosition - vWorldPos);
        vec3 Nw = normalize(vWorldNorm);
        float ndv = clamp(dot(Nw, Vw), 0.0, 1.0);

        vec3 innerP = vObjPos - normalize(vObjView) * 0.22;
        float n1 = msNoise(innerP * 3.4);
        float n2 = msNoise(innerP * 6.8 + vec3(1.8, -2.2, 2.7));
        float fractureLine = pow(1.0 - abs(sin((innerP.x * 4.4 + innerP.y * 5.2 - innerP.z * 3.4) + n1 * 3.2)), 4.0);

        vec3 schillerAxis = normalize(vec3(-0.28, 0.36, 0.89));
        vec3 nPerturbed = normalize(Nw + vec3(n1 - 0.5, n2 - 0.5, 0.0) * 0.26);
        float mainBillow = pow(clamp(dot(nPerturbed, schillerAxis), 0.0, 1.0), 4.2);
        float secondaryArc = pow(clamp(1.0 - abs(ndv - (0.48 + (n1 - 0.5) * 0.28)) * 2.5, 0.0, 1.0), 2.8);
        float rimHalo = pow(1.0 - ndv, 2.2);

        float inkMask = smoothstep(0.24, 0.52, dot(diffuseColor.rgb, vec3(0.333)));

        vec3 deepMoonBlue = vec3(0.06, 0.48, 1.15);
        vec3 electricIce  = vec3(0.24, 0.88, 1.38);
        vec3 pearlWhite   = vec3(0.95, 0.99, 1.18);
        vec3 lunarViolet  = vec3(0.58, 0.44, 1.22);

        vec3 schiller = deepMoonBlue * secondaryArc * 1.35
                      + electricIce * mainBillow * 1.65
                      + pearlWhite * pow(mainBillow, 2.6) * 0.75
                      + electricIce * fractureLine * (0.45 + 0.65 * mainBillow) * 0.82
                      + lunarViolet * rimHalo * (0.55 + 0.45 * n2);

        diffuseColor.rgb *= mix(vec3(0.54, 0.62, 0.76), vec3(1.06, 1.10, 1.16), clamp(mainBillow + secondaryArc * 0.55, 0.0, 1.0));
        totalEmissiveRadiance += schiller * 1.08 * inkMask;`,
      );
  };
  mat.customProgramCacheKey = () => "spellwake-moonstone-adularescence-v2";
}

function applyLabradoriteShader(mat: THREE.MeshPhysicalMaterial): void {
  mat.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec3 vObjPos;
        varying vec3 vObjNormal;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;`,
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
        vObjPos = position;
        vObjNormal = normalize(normal);
        vec4 wp = modelMatrix * vec4(transformed, 1.0);
        vWorldPos = wp.xyz;
        vWorldNorm = normalize(mat3(modelMatrix) * normal);`,
      );

    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        `#include <common>
        varying vec3 vObjPos;
        varying vec3 vObjNormal;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;

        float lbHash(vec3 p) {
          p = fract(p * 0.3183099 + 0.1);
          p *= 17.0;
          return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
        }
        float lbNoise(vec3 x) {
          vec3 i = floor(x);
          vec3 f = fract(x);
          f = f * f * (3.0 - 2.0 * f);
          return mix(
            mix(mix(lbHash(i + vec3(0,0,0)), lbHash(i + vec3(1,0,0)), f.x),
                mix(lbHash(i + vec3(0,1,0)), lbHash(i + vec3(1,1,0)), f.x), f.y),
            mix(mix(lbHash(i + vec3(0,0,1)), lbHash(i + vec3(1,0,1)), f.x),
                mix(lbHash(i + vec3(0,1,1)), lbHash(i + vec3(1,1,1)), f.x), f.y), f.z);
        }`,
      )
      .replace(
        "#include <emissivemap_fragment>",
        `#include <emissivemap_fragment>
        vec3 Vw = normalize(cameraPosition - vWorldPos);
        vec3 Nw = normalize(vWorldNorm);

        float warp = lbNoise(vObjPos * 2.4) * 0.42;
        float twinCoord = dot(vObjPos, normalize(vec3(0.75, 0.55, -0.36))) + warp * 0.18;
        float fineLamellae = 0.84 + 0.16 * sin(twinCoord * 72.0);
        float crystalPlate = smoothstep(0.28, 0.78, lbNoise(vec3(twinCoord * 3.8, vObjPos.y * 2.2, vObjPos.z * 2.2)));
        float hairline = smoothstep(0.008, 0.026, abs(fract(twinCoord * 2.2 + 0.15) - 0.5));

        vec3 tealAxis  = normalize(vec3(-0.34, 0.24, 0.91));
        vec3 goldAxis  = normalize(vec3( 0.42, 0.42, 0.80));
        vec3 blueAxis  = normalize(vec3(-0.48, -0.34, 0.81));

        float fTeal = pow(clamp(dot(Nw, tealAxis), 0.0, 1.0), 5.8) * (0.42 + 0.58 * crystalPlate);
        float fGold = pow(clamp(dot(Nw, goldAxis), 0.0, 1.0), 7.5) * smoothstep(0.36, 0.80, lbNoise(vObjPos * 3.2));
        float fBlue = pow(clamp(dot(Nw, blueAxis), 0.0, 1.0), 5.2) * (0.55 + 0.45 * fineLamellae);

        float stoneMask = 1.0 - smoothstep(0.28, 0.52, dot(diffuseColor.rgb, vec3(0.333)));

        vec3 cPeacock = vec3(0.00, 0.94, 0.84);
        vec3 cCobalt  = vec3(0.04, 0.44, 1.08);
        vec3 cGold    = vec3(1.22, 0.78, 0.08);

        vec3 flash = (cPeacock * fTeal * 1.50 + cGold * fGold * 1.85 + cCobalt * fBlue * 1.15)
                   * fineLamellae * (0.68 + 0.32 * hairline);

        totalEmissiveRadiance += flash * stoneMask;`,
      );
  };
  mat.customProgramCacheKey = () => "spellwake-labradorite-flash-v2";
}

function applyDichroicShader(mat: THREE.MeshPhysicalMaterial, boost = 1.0): void {
  mat.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        "#include <common>\nvarying vec3 vWorldPosD;\nvarying vec3 vWorldNormD;",
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
        vWorldPosD = (modelMatrix * vec4(transformed, 1.0)).xyz;
        vWorldNormD = normalize(mat3(modelMatrix) * normal);`,
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        "#include <common>\nvarying vec3 vWorldPosD;\nvarying vec3 vWorldNormD;",
      )
      .replace(
        "#include <emissivemap_fragment>",
        `#include <emissivemap_fragment>
        vec3 Vd = normalize(cameraPosition - vWorldPosD);
        vec3 Nd = normalize(vWorldNormD);
        float ndv = clamp(dot(Nd, Vd), 0.0, 1.0);
        float shift = (1.0 - ndv) * 2.8 + dot(Nd, vec3(0.45, 0.55, 0.25)) * 1.4;
        vec3 emerald = vec3(0.06, 0.95, 0.68);
        vec3 cyan    = vec3(0.12, 0.78, 1.15);
        vec3 violet  = vec3(0.74, 0.34, 1.18);
        vec3 rose    = vec3(1.15, 0.56, 0.76);
        vec3 c1 = mix(emerald, cyan, smoothstep(0.0, 1.1, shift));
        vec3 c2 = mix(violet, rose, smoothstep(1.2, 2.5, shift));
        vec3 prismCol = mix(c1, c2, smoothstep(0.7, 2.1, shift));
        float fres = pow(1.0 - ndv, 1.85);
        float inkMask = 1.0 - smoothstep(0.62, 0.88, dot(diffuseColor.rgb, vec3(0.333)));
        totalEmissiveRadiance += prismCol * (0.28 + fres * 1.18) * ${boost.toFixed(2)} * (0.35 + 0.65 * inkMask);`,
      );
  };
  mat.customProgramCacheKey = () => `spellwake-dichroic-prism-v1-${boost.toFixed(2)}`;
}

function createRubyCoreMaterial(): THREE.MeshPhysicalMaterial {
  const mat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(0x5a000d),
    emissive: new THREE.Color(0x280005),
    emissiveIntensity: 0.75,
    roughness: 0.06,
    metalness: 0.14,
    clearcoat: 1.0,
    clearcoatRoughness: 0.04,
    flatShading: true,
  });
  mat.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace(
        "#include <common>",
        "#include <common>\nvarying vec3 vWorldPos;\nvarying vec3 vWorldNorm;",
      )
      .replace(
        "#include <begin_vertex>",
        `#include <begin_vertex>
        vWorldPos = (modelMatrix * vec4(transformed, 1.0)).xyz;
        vWorldNorm = normalize(mat3(modelMatrix) * normal);`,
      );
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <common>",
        "#include <common>\nvarying vec3 vWorldPos;\nvarying vec3 vWorldNorm;",
      )
      .replace(
        "#include <emissivemap_fragment>",
        `#include <emissivemap_fragment>
        vec3 Vw = normalize(cameraPosition - vWorldPos);
        vec3 Nw = normalize(vWorldNorm);
        float ndv = clamp(dot(Nw, Vw), 0.0, 1.0);
        vec3 keyDir = normalize(vec3(-0.45, 0.65, 0.60));
        float facetGlint = pow(clamp(dot(Nw, keyDir), 0.0, 1.0), 4.0);
        float heart = pow(ndv, 2.2);
        float rim = pow(1.0 - ndv, 3.0);
        totalEmissiveRadiance += vec3(1.55, 0.015, 0.055) * heart * 0.95
                               + vec3(2.15, 0.04, 0.09) * facetGlint * 1.15
                               + vec3(0.95, 0.01, 0.04) * rim * 0.65;`,
      );
  };
  mat.customProgramCacheKey = () => "spellwake-ruby-core-v2";
  return mat;
}

// =============================================================================
// 6. HOLLOW METAL CAGES, LIVING FLAME, LIQUID CORE, & ASTROLABE MECHANISM
// =============================================================================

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

function createOrientedStrut(
  pA: THREE.Vector3,
  pB: THREE.Vector3,
  radiusTop: number,
  radiusBot: number,
  radialSegs = 6,
): THREE.BufferGeometry {
  const dir = new THREE.Vector3().subVectors(pB, pA);
  const len = dir.length();
  const geo = new THREE.CylinderGeometry(radiusTop, radiusBot, len, radialSegs, 1, false);
  const mid = new THREE.Vector3().addVectors(pA, pB).multiplyScalar(0.5);
  const quat = new THREE.Quaternion().setFromUnitVectors(
    new THREE.Vector3(0, 1, 0),
    dir.clone().normalize(),
  );
  const mat = new THREE.Matrix4().compose(mid, quat, new THREE.Vector3(1, 1, 1));
  geo.applyMatrix4(mat);
  const nonIndexed = geo.toNonIndexed();
  geo.dispose();
  return nonIndexed;
}

function createHollowNumeralTexture(
  num: number,
  fgColor: string,
  rimColor: string,
  style: "filigree" | "astrolabe",
  face20Emblem: Dice3DEmblemKind | null,
  accentColor: string | null,
): THREE.CanvasTexture {
  const c = document.createElement("canvas");
  c.width = 160;
  c.height = 160;
  const ctx = c.getContext("2d")!;
  ctx.clearRect(0, 0, 160, 160);

  ctx.save();
  if (style === "filigree") {
    ctx.fillStyle = "rgba(12, 9, 10, 0.94)";
    ctx.beginPath();
    ctx.arc(80, 80, 56, 0, Math.PI * 2);
    ctx.fill();
    ctx.strokeStyle = rimColor;
    ctx.lineWidth = 7;
    ctx.stroke();
    ctx.strokeStyle = "rgba(255, 244, 212, 0.65)";
    ctx.lineWidth = 2.2;
    ctx.beginPath();
    ctx.arc(80, 80, 47, 0, Math.PI * 2);
    ctx.stroke();
  } else {
    ctx.fillStyle = "rgba(14, 18, 26, 0.95)";
    ctx.beginPath();
    for (let i = 0; i < 8; i++) {
      const a = (i / 8) * Math.PI * 2 + Math.PI / 8;
      const r = 56;
      const px = 80 + Math.cos(a) * r;
      const py = 80 + Math.sin(a) * r;
      if (i === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    }
    ctx.closePath();
    ctx.fill();
    ctx.strokeStyle = rimColor;
    ctx.lineWidth = 7;
    ctx.stroke();
  }

  if (num === 20 && face20Emblem) {
    drawD20CrestIcon(ctx, face20Emblem, 80, 80, {
      fill: fgColor,
      stroke: "rgba(6, 8, 12, 0.72)",
      strokeW: 2.0,
      scale: style === "filigree" ? 0.96 : 0.98,
      accentFill: accentColor,
    });
  } else {
    const label = String(num);
    ctx.font = `700 ${num >= 10 ? 58 : 64}px Georgia, "Palatino Linotype", serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillStyle = fgColor;
    ctx.fillText(label, 80, 82);
    if (num === 6 || num === 9) {
      ctx.fillRect(66, 114, 28, 5);
    }
  }
  ctx.restore();

  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 8;
  return tex;
}

function buildHollowMetalD20Cage(
  radius: number,
  primaryMat: THREE.Material,
  trimMat: THREE.Material,
  badgeStyle: "filigree" | "astrolabe",
  face20Emblem: Dice3DEmblemKind,
  face20Accent: string,
  track: ResourceTracker,
): THREE.Group {
  const group = new THREE.Group();
  const topo = getIcosahedronTopology(radius);
  const { verts, faces, faceNumbers, edges } = topo;

  const primaryGeos: THREE.BufferGeometry[] = [];
  const trimGeos: THREE.BufferGeometry[] = [];

  const strutR = radius * 0.056;
  for (const e of edges) {
    primaryGeos.push(createOrientedStrut(verts[e.u]!, verts[e.v]!, strutR, strutR, 6));
  }

  for (const v of verts) {
    const rawBoss = new THREE.IcosahedronGeometry(strutR * 1.48, 0);
    const boss = rawBoss.index ? rawBoss.toNonIndexed() : rawBoss;
    if (boss !== rawBoss) rawBoss.dispose();
    boss.translate(v.x, v.y, v.z);
    trimGeos.push(boss);
  }

  const fgColor = badgeStyle === "filigree" ? "#f7deab" : "#e8cf97";
  const rimColor = badgeStyle === "filigree" ? "#d7b77c" : "#c9a66b";
  const domReady = hasDomCanvas();

  faces.forEach(([a, b, c], fIdx) => {
    const va = verts[a]!;
    const vb = verts[b]!;
    const vc = verts[c]!;
    const center = new THREE.Vector3()
      .add(va)
      .add(vb)
      .add(vc)
      .multiplyScalar(1 / 3);
    const normal = center.clone().normalize();
    const inset = 0.16;
    const pa = va.clone().lerp(center, inset);
    const pb = vb.clone().lerp(center, inset);
    const pc = vc.clone().lerp(center, inset);

    const railR = radius * 0.022;
    trimGeos.push(createOrientedStrut(pa, pb, railR, railR, 5));
    trimGeos.push(createOrientedStrut(pb, pc, railR, railR, 5));
    trimGeos.push(createOrientedStrut(pc, pa, railR, railR, 5));

    const num = faceNumbers[fIdx]!;
    const isCrestFace = num === 20;

    const badgePos = center
      .clone()
      .lerp(pb.clone().add(pc).multiplyScalar(0.5), isCrestFace ? 0.42 : 0.54);
    const anchorL = pb.clone().lerp(pc, 0.34);
    const anchorR = pb.clone().lerp(pc, 0.66);
    trimGeos.push(
      createOrientedStrut(anchorL, badgePos, radius * 0.014, radius * 0.014, 4),
    );
    trimGeos.push(
      createOrientedStrut(anchorR, badgePos, radius * 0.014, radius * 0.014, 4),
    );

    if (domReady) {
      const localUp = new THREE.Vector3()
        .subVectors(va, center)
        .projectOnPlane(normal)
        .normalize();
      const localRight = new THREE.Vector3()
        .crossVectors(localUp, normal)
        .normalize();
      const basis = new THREE.Matrix4().makeBasis(localRight, localUp, normal);

      const tex = track.tex(
        createHollowNumeralTexture(
          num,
          fgColor,
          rimColor,
          badgeStyle,
          face20Emblem,
          face20Accent,
        ),
      );
      const badgeMat = track.mat(
        new THREE.MeshStandardMaterial({
          map: tex,
          alphaTest: 0.45,
          roughness: 0.32,
          metalness: 0.42,
          emissive: new THREE.Color(0x281e10),
          emissiveIntensity: 0.35,
          side: THREE.DoubleSide,
        }),
      );
      const badgeSize = radius * (isCrestFace ? 0.35 : 0.29);
      const badgeGeo = track.geo(new THREE.PlaneGeometry(badgeSize, badgeSize));
      const badgeMesh = new THREE.Mesh(badgeGeo, badgeMat);
      badgeMesh.position.copy(badgePos).addScaledVector(normal, radius * 0.018);
      badgeMesh.quaternion.setFromRotationMatrix(basis);
      group.add(badgeMesh);
    }
  });

  const mergedPrimary = track.geo(mergeGeometries(primaryGeos, false));
  const mergedTrim = track.geo(mergeGeometries(trimGeos, false));
  for (const g of primaryGeos) g.dispose();
  for (const g of trimGeos) g.dispose();

  const primaryMesh = new THREE.Mesh(mergedPrimary, primaryMat);
  primaryMesh.castShadow = true;
  primaryMesh.receiveShadow = true;
  const trimMesh = new THREE.Mesh(mergedTrim, trimMat);
  trimMesh.castShadow = true;
  group.add(primaryMesh, trimMesh);
  return group;
}

function buildHollowMetalD6Cage(
  halfSize: number,
  primaryMat: THREE.Material,
  trimMat: THREE.Material,
  track: ResourceTracker,
): THREE.Group {
  const group = new THREE.Group();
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
  const edges: [number, number][] = [
    [0, 1], [1, 2], [2, 3], [3, 0],
    [4, 5], [5, 6], [6, 7], [7, 4],
    [0, 4], [1, 5], [2, 6], [3, 7],
  ];
  const primaryGeos: THREE.BufferGeometry[] = [];
  const trimGeos: THREE.BufferGeometry[] = [];
  const strutR = halfSize * 0.115;

  for (const [u, v] of edges) {
    primaryGeos.push(createOrientedStrut(verts[u]!, verts[v]!, strutR, strutR, 6));
  }
  for (const v of verts) {
    const rawCorner = new THREE.OctahedronGeometry(strutR * 1.55, 0);
    const corner = rawCorner.index ? rawCorner.toNonIndexed() : rawCorner;
    if (corner !== rawCorner) rawCorner.dispose();
    corner.translate(v.x, v.y, v.z);
    trimGeos.push(corner);
  }

  const faces: [number, number, number, number][] = [
    [0, 1, 2, 3],
    [5, 4, 7, 6],
    [3, 2, 6, 7],
    [4, 5, 1, 0],
    [1, 5, 6, 2],
    [4, 0, 3, 7],
  ];
  for (const f of faces) {
    for (let k = 0; k < 4; k++) {
      const prev = verts[f[(k + 3) % 4]!]!;
      const curr = verts[f[k]!]!;
      const next = verts[f[(k + 1) % 4]!]!;
      const p1 = curr.clone().lerp(prev, 0.28);
      const p2 = curr.clone().lerp(next, 0.28);
      trimGeos.push(
        createOrientedStrut(p1, p2, halfSize * 0.045, halfSize * 0.045, 5),
      );
    }
  }

  const mergedPrimary = track.geo(mergeGeometries(primaryGeos, false));
  const mergedTrim = track.geo(mergeGeometries(trimGeos, false));
  for (const g of primaryGeos) g.dispose();
  for (const g of trimGeos) g.dispose();

  group.add(new THREE.Mesh(mergedPrimary, primaryMat));
  group.add(new THREE.Mesh(mergedTrim, trimMat));
  return group;
}

type EmberSeed = {
  phase: number;
  radius: number;
  angle: number;
  spin: number;
  s: number;
};

type LivingFlameRig = {
  group: THREE.Group;
  phaseUniform: { value: number };
  updateEmbers(t: number): void;
};

function createLivingFlameCore(
  scale: number,
  track: ResourceTracker,
): LivingFlameRig {
  const group = new THREE.Group();
  const phaseUniform = { value: 0 };

  const makeFlameTongue = (
    rad: number,
    height: number,
    twist: number,
    phaseOffset: number,
    yOff: number,
    erodeStrength: number,
    isHeart: boolean,
  ): THREE.Mesh => {
    const geo = track.geo(new THREE.SphereGeometry(1, 20, 24));
    const pos = geo.attributes.position as THREE.BufferAttribute;
    for (let i = 0; i < pos.count; i++) {
      const x = pos.getX(i);
      const y = pos.getY(i);
      const z = pos.getZ(i);
      const t = (y + 1) * 0.5;
      const taper =
        Math.pow(Math.max(0.0, 1.0 - t), 0.88) *
        Math.sin(Math.pow(t, 0.45) * Math.PI);
      const ang = Math.atan2(z, x) + t * twist;
      const r = Math.hypot(x, z) * taper * rad * 1.25;
      const rib = 1.0 + 0.22 * Math.sin(ang * 3.0 + t * 5.0);
      pos.setXYZ(
        i,
        Math.cos(ang) * r * rib,
        (t - 0.44) * height + yOff,
        Math.sin(ang) * r * rib,
      );
    }
    geo.computeVertexNormals();

    const mat = track.mat(
      new THREE.ShaderMaterial({
        uniforms: {
          uPhase: phaseUniform,
          uOffset: { value: phaseOffset },
          uErode: { value: erodeStrength },
          uIsHeart: { value: isHeart ? 1.0 : 0.0 },
        },
        side: THREE.DoubleSide,
        transparent: false,
        vertexShader: `
          uniform float uPhase;
          uniform float uOffset;
          varying vec3 vLocal;
          varying vec3 vNorm;
          varying vec3 vWorldPos;
          varying float vH;
          void main() {
            vec3 p = position;
            float h = clamp((p.y + 0.34) / 0.68, 0.0, 1.0);
            vH = h;
            float swayX = sin(uPhase * 2.0 + h * 5.2 + uOffset) * 0.075 * h * h
                        + cos(uPhase * 3.0 - h * 7.0 + uOffset) * 0.032 * h;
            float swayZ = cos(uPhase * 2.0 + h * 4.8 + uOffset * 1.4) * 0.075 * h * h;
            p.x += swayX;
            p.z += swayZ;
            vLocal = p;
            vNorm = normalize(mat3(modelMatrix) * normal);
            vec4 wp = modelMatrix * vec4(p, 1.0);
            vWorldPos = wp.xyz;
            gl_Position = projectionMatrix * viewMatrix * wp;
          }
        `,
        fragmentShader: `
          uniform float uPhase;
          uniform float uOffset;
          uniform float uErode;
          uniform float uIsHeart;
          varying vec3 vLocal;
          varying vec3 vNorm;
          varying vec3 vWorldPos;
          varying float vH;

          float flameTurb(vec3 p, float ph) {
            float v = 0.0;
            v += sin(p.x * 11.0 + sin(p.y * 10.0 - ph * 2.0 + uOffset) * 1.9) * 0.36;
            v += cos(p.z * 11.5 + cos(p.y * 12.0 - ph * 3.0 - uOffset) * 1.7) * 0.36;
            v += sin((p.x - p.z) * 14.0 - p.y * 15.0 + ph * 4.0) * 0.28;
            return v * 0.5 + 0.5;
          }

          void main() {
            float turb = flameTurb(vLocal * 2.2, uPhase);
            float cut = (vH * 0.96 + (1.0 - turb) * 0.62) * uErode;
            if (cut > 0.84) discard;

            vec3 Vw = normalize(cameraPosition - vWorldPos);
            float ndv = abs(dot(normalize(vNorm), Vw));

            float heat = clamp((1.0 - vH * 0.90) * 0.58 + ndv * 0.30 + turb * 0.24 + uIsHeart * 0.28, 0.0, 1.0);
            vec3 cDeepRed = vec3(1.55, 0.02, 0.002);
            vec3 cOrange  = vec3(3.10, 0.38, 0.008);
            vec3 cAmber   = vec3(3.80, 1.20, 0.03);
            vec3 cCore    = vec3(4.20, 2.95, 0.48);

            vec3 col = mix(cDeepRed, cOrange, smoothstep(0.08, 0.38, heat));
            col = mix(col, cAmber, smoothstep(0.38, 0.72, heat));
            col = mix(col, cCore, smoothstep(0.74, 0.98, heat));
            gl_FragColor = vec4(col, 1.0);
          }
        `,
      }),
    );

    return new THREE.Mesh(geo, mat);
  };

  group.add(makeFlameTongue(0.21 * scale, 0.62 * scale, 1.4, 0.0, -0.06 * scale, 0.12, true));
  for (let i = 0; i < 4; i++) {
    const ang = (i / 4) * Math.PI * 2 + 0.4;
    const tongue = makeFlameTongue(
      0.18 * scale,
      0.84 * scale,
      2.5 * (i % 2 === 0 ? 1 : -1),
      ang,
      -0.01 * scale,
      1.12,
      false,
    );
    tongue.position.set(Math.cos(ang) * 0.065 * scale, 0, Math.sin(ang) * 0.065 * scale);
    tongue.rotation.y = ang;
    group.add(tongue);
  }

  const emberCount = scale > 0.7 ? 42 : 18;
  const emberGeo = track.geo(new THREE.OctahedronGeometry(0.028 * scale, 0));
  const emberMat = track.mat(
    new THREE.MeshBasicMaterial({ color: new THREE.Color(3.2, 1.35, 0.14) }),
  );
  const embers = new THREE.InstancedMesh(emberGeo, emberMat, emberCount);
  const rand = mulberry32(scale > 0.7 ? 601 : 602);
  const seeds: EmberSeed[] = [];
  for (let i = 0; i < emberCount; i++) {
    seeds.push({
      phase: rand() * Math.PI * 2,
      radius: (0.18 + rand() * 0.28) * scale,
      angle: rand() * Math.PI * 2,
      spin: (rand() > 0.5 ? 1 : -1) * (1 + Math.floor(rand() * 2)),
      s: 0.55 + rand() * 0.9,
    });
  }
  group.add(embers);

  const dummy = new THREE.Object3D();
  return {
    group,
    phaseUniform,
    updateEmbers(t: number): void {
      for (let i = 0; i < seeds.length; i++) {
        const sd = seeds[i]!;
        const u = ((t / (Math.PI * 2) + sd.phase / (Math.PI * 2)) % 1.0 + 1.0) % 1.0;
        const y = (u - 0.5) * 0.88 * scale;
        const r = sd.radius * (1.0 - Math.abs(u - 0.5) * 0.65);
        const a = sd.angle + t * sd.spin;
        const env = Math.sin(u * Math.PI);
        dummy.position.set(Math.cos(a) * r, y, Math.sin(a) * r);
        dummy.rotation.set(t * 2 + sd.phase, t * 3, 0);
        dummy.scale.setScalar(sd.s * env);
        dummy.updateMatrix();
        embers.setMatrixAt(i, dummy.matrix);
      }
      embers.instanceMatrix.needsUpdate = true;
    },
  };
}

type FlakeSeed = {
  pos: THREE.Vector3;
  rx: number;
  ry: number;
  rz: number;
  spin: number;
  s: number;
};

type LiquidCoreRig = {
  group: THREE.Group;
  phaseUniform: { value: number };
  updateFlakes(t: number): void;
};

function createStormglassLiquidCore(
  scale: number,
  heartRgb: [number, number, number],
  track: ResourceTracker,
): LiquidCoreRig {
  const group = new THREE.Group();
  const phaseUniform = { value: 0 };

  const nebulaMat = track.mat(
    new THREE.ShaderMaterial({
      uniforms: { uPhase: phaseUniform },
      side: THREE.DoubleSide,
      transparent: false,
      vertexShader: `
        varying vec2 vUv;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;
        void main() {
          vUv = uv;
          vWorldPos = (modelMatrix * vec4(position, 1.0)).xyz;
          vWorldNorm = normalize(mat3(modelMatrix) * normal);
          gl_Position = projectionMatrix * viewMatrix * vec4(vWorldPos, 1.0);
        }
      `,
      fragmentShader: `
        uniform float uPhase;
        varying vec2 vUv;
        varying vec3 vWorldPos;
        varying vec3 vWorldNorm;
        void main() {
          float wave = sin(vUv.x * 18.8495 - uPhase * 2.0 + sin(vUv.y * 6.2831 + uPhase) * 1.4) * 0.5 + 0.5;
          float wisp = sin(vUv.x * 31.4159 + uPhase * 3.0) * cos(vUv.y * 12.566 - uPhase * 2.0);
          float edge = sin(vUv.x * 3.14159);
          if (edge * (0.65 + 0.35 * wave) + wisp * 0.18 < 0.24) discard;

          vec3 Vw = normalize(cameraPosition - vWorldPos);
          float fres = 1.0 - abs(dot(normalize(vWorldNorm), Vw));

          vec3 cDeep   = vec3(0.08, 0.24, 0.85);
          vec3 cCyan   = vec3(0.14, 1.35, 1.35);
          vec3 cViolet = vec3(0.75, 0.34, 1.35);
          vec3 cStar   = vec3(1.65, 1.95, 2.25);

          vec3 col = mix(cDeep, cCyan, smoothstep(0.2, 0.78, wave));
          col = mix(col, cViolet, smoothstep(0.3, 0.9, fres));
          col += cStar * pow(wave * edge, 4.0) * 0.65;
          gl_FragColor = vec4(col, 1.0);
        }
      `,
    }),
  );

  for (let r = 0; r < 3; r++) {
    const pts: THREE.Vector3[] = [];
    const baseAng = (r / 3) * Math.PI * 2;
    const steps = 32;
    for (let i = 0; i <= steps; i++) {
      const u = i / steps;
      const ang = baseAng + u * Math.PI * 2.4;
      const rad = (0.12 + 0.24 * Math.sin(u * Math.PI)) * scale;
      const y = (u - 0.5) * 0.78 * scale;
      pts.push(new THREE.Vector3(Math.cos(ang) * rad, y, Math.sin(ang) * rad));
    }
    const curve = new THREE.CatmullRomCurve3(pts);
    const tube = track.geo(
      new THREE.TubeGeometry(curve, 40, (0.048 - r * 0.006) * scale, 8, false),
    );
    group.add(new THREE.Mesh(tube, nebulaMat));
  }

  const heart = new THREE.Mesh(
    track.geo(new THREE.IcosahedronGeometry(0.13 * scale, 1)),
    track.mat(
      new THREE.MeshBasicMaterial({
        color: new THREE.Color(heartRgb[0], heartRgb[1], heartRgb[2]),
      }),
    ),
  );
  group.add(heart);

  const flakeCount = scale > 0.7 ? 230 : 92;
  const hexGeo = track.geo(
    new THREE.CylinderGeometry(0.036 * scale, 0.036 * scale, 0.005 * scale, 6),
  );
  const flakeMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: 0xffffff,
      metalness: 0.96,
      roughness: 0.1,
      emissive: new THREE.Color(0x2d4a5e),
      emissiveIntensity: 0.55,
    }),
  );
  const flakes = new THREE.InstancedMesh(hexGeo, flakeMat, flakeCount);
  const rand = mulberry32(scale > 0.7 ? 701 : 702);
  const seeds: FlakeSeed[] = [];
  const palette = [
    new THREE.Color(0xffe074),
    new THREE.Color(0xffc940),
    new THREE.Color(0xffe994),
    new THREE.Color(0x5ef6ff),
    new THREE.Color(0xbceeff),
    new THREE.Color(0xa68cff),
  ];

  for (let i = 0; i < flakeCount; i++) {
    const u = rand();
    const v = rand();
    const theta = u * Math.PI * 2;
    const phi = Math.acos(2 * v - 1);
    const r = (0.17 + Math.cbrt(rand()) * 0.39) * scale;
    const pos = new THREE.Vector3(
      r * Math.sin(phi) * Math.cos(theta),
      r * Math.cos(phi),
      r * Math.sin(phi) * Math.sin(theta),
    );
    seeds.push({
      pos,
      rx: rand() * Math.PI * 2,
      ry: rand() * Math.PI * 2,
      rz: rand() * Math.PI * 2,
      spin: (rand() > 0.5 ? 1 : -1) * (1 + Math.floor(rand() * 2)),
      s: 0.55 + rand() * 0.85,
    });
    flakes.setColorAt(i, palette[Math.floor(rand() * palette.length)]!);
  }
  if (flakes.instanceColor) flakes.instanceColor.needsUpdate = true;
  group.add(flakes);

  const dummy = new THREE.Object3D();
  return {
    group,
    phaseUniform,
    updateFlakes(t: number): void {
      for (let i = 0; i < seeds.length; i++) {
        const sd = seeds[i]!;
        const swirlAng = t * 0.5 * (sd.spin > 0 ? 1 : -1);
        const cosA = Math.cos(swirlAng);
        const sinA = Math.sin(swirlAng);
        const px = sd.pos.x * cosA - sd.pos.z * sinA;
        const pz = sd.pos.x * sinA + sd.pos.z * cosA;
        const py = sd.pos.y + Math.sin(t + sd.rx) * 0.025;
        dummy.position.set(px, py, pz);
        dummy.rotation.set(sd.rx + t * sd.spin, sd.ry + t * 2, sd.rz);
        dummy.scale.setScalar(sd.s);
        dummy.updateMatrix();
        flakes.setMatrixAt(i, dummy.matrix);
      }
      flakes.instanceMatrix.needsUpdate = true;
    },
  };
}

type AstrolabeRig = {
  group: THREE.Group;
  rings: THREE.Group[];
  star: THREE.Group;
};

function createAstrolabeMechanism(
  scale: number,
  ringCount: number,
  variant: "sapphire-astrolabe" | "amethyst-astrolabe",
  track: ResourceTracker,
): AstrolabeRig {
  const group = new THREE.Group();
  const isAmethyst = variant === "amethyst-astrolabe";

  const brassMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: new THREE.Color(isAmethyst ? 0xf2d99a : 0xf0cc7c),
      metalness: 0.96,
      roughness: 0.18,
    }),
  );
  const darkBrassMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: new THREE.Color(isAmethyst ? 0xd2dce8 : 0xc29b54),
      metalness: 0.94,
      roughness: 0.24,
    }),
  );

  const radii =
    ringCount === 3
      ? [0.56 * scale, 0.44 * scale, 0.31 * scale]
      : [0.27 * scale, 0.19 * scale];
  const rings: THREE.Group[] = [];

  radii.forEach((rad, idx) => {
    const ringGroup = new THREE.Group();
    const tubeR = (0.033 - idx * 0.004) * scale;
    const torusGeo = track.geo(new THREE.TorusGeometry(rad, tubeR, 8, 42));
    ringGroup.add(new THREE.Mesh(torusGeo, idx % 2 === 0 ? brassMat : darkBrassMat));

    const tickCount = 12 - idx * 2;
    const tickGeos: THREE.BufferGeometry[] = [];
    for (let k = 0; k < tickCount; k++) {
      const a = (k / tickCount) * Math.PI * 2;
      const isCardinal = k % 3 === 0;
      const rawTick = new THREE.BoxGeometry(
        (isCardinal ? 0.044 : 0.025) * scale,
        (isCardinal ? 0.024 : 0.015) * scale,
        tubeR * 2.2,
      );
      const tick = rawTick.toNonIndexed();
      rawTick.dispose();
      tick.rotateZ(a);
      tick.translate(
        Math.cos(a) * (rad + tubeR * 0.7),
        Math.sin(a) * (rad + tubeR * 0.7),
        0,
      );
      tickGeos.push(tick);
    }
    const mergedTicks = track.geo(mergeGeometries(tickGeos, false));
    for (const g of tickGeos) g.dispose();
    ringGroup.add(new THREE.Mesh(mergedTicks, brassMat));

    const pinLen = 0.06 * scale;
    const pinGeo = track.geo(
      new THREE.CylinderGeometry(tubeR * 0.5, tubeR * 0.5, pinLen, 6),
    );
    for (const sign of [-1, 1]) {
      const pin = new THREE.Mesh(pinGeo, brassMat);
      pin.position.set(sign * (rad - tubeR * 1.4), 0, 0);
      pin.rotation.z = Math.PI / 2;
      ringGroup.add(pin);
    }

    group.add(ringGroup);
    rings.push(ringGroup);
  });

  const starGroup = new THREE.Group();
  const crystalMat = track.mat(
    new THREE.MeshPhysicalMaterial({
      color: new THREE.Color(isAmethyst ? 0x9b30ff : 0x1f8aff),
      emissive: new THREE.Color(isAmethyst ? 0xd27cff : 0x3bc8ff),
      emissiveIntensity: 2.5,
      roughness: 0.06,
      metalness: 0.12,
      clearcoat: 1.0,
      flatShading: true,
    }),
  );
  const coreCrystal = new THREE.Mesh(
    track.geo(new THREE.OctahedronGeometry(0.17 * scale, 0)),
    crystalMat,
  );
  starGroup.add(coreCrystal);

  const spikeMat = track.mat(
    new THREE.MeshBasicMaterial({
      color: isAmethyst
        ? new THREE.Color(2.2, 1.4, 3.2)
        : new THREE.Color(1.4, 2.4, 3.2),
    }),
  );
  const spikeGeo = track.geo(new THREE.OctahedronGeometry(0.062 * scale, 0));
  for (const rot of [
    [0, 0, 0],
    [Math.PI / 2, 0, 0],
    [0, 0, Math.PI / 2],
  ] as const) {
    const spike = new THREE.Mesh(spikeGeo, spikeMat);
    spike.scale.set(0.48, 3.4, 0.48);
    spike.rotation.set(rot[0], rot[1], rot[2]);
    starGroup.add(spike);
  }
  group.add(starGroup);
  return { group, rings, star: starGroup };
}

// =============================================================================
// 7. DOUBLE-SIDED D2 COIN BUILDER (THEMED HEADS + SPELLWAKE LOGO TAILS)
// =============================================================================

function drawThemedHeadsEmblem(
  ctx: CanvasRenderingContext2D,
  emblemType: Dice3DEmblemKind,
  cx: number,
  cy: number,
  color: string,
  accentColor: string | null = null,
  scale = 1.0,
): void {
  ctx.save();
  ctx.translate(cx, cy);
  ctx.scale(scale, scale);
  ctx.fillStyle = color;
  ctx.strokeStyle = color;

  const drawLaurelFrame = (radius = 152, leafCount = 7): void => {
    for (const side of [-1, 1]) {
      ctx.save();
      ctx.scale(side, 1);
      ctx.lineWidth = 7.2;
      ctx.lineCap = "round";
      ctx.beginPath();
      ctx.arc(0, 4, radius, Math.PI * 0.43, -Math.PI * 0.34, true);
      ctx.stroke();

      for (let i = 0; i < leafCount; i++) {
        const ang = Math.PI * 0.35 - i * ((Math.PI * 0.66) / (leafCount - 1));
        const lx = Math.cos(ang) * radius;
        const ly = 4 + Math.sin(ang) * radius;
        const tangent = ang - Math.PI * 0.5;
        const leafLen = 27 - i * 1.0;
        const leafWid = 10.2 - i * 0.3;
        for (const dir of [-1, 1]) {
          ctx.save();
          ctx.translate(lx, ly);
          ctx.rotate(tangent + dir * 0.56);
          ctx.beginPath();
          ctx.moveTo(0, 0);
          ctx.quadraticCurveTo(leafLen * 0.45, -leafWid, leafLen, 0);
          ctx.quadraticCurveTo(leafLen * 0.45, leafWid, 0, 0);
          ctx.closePath();
          ctx.fill();
          ctx.restore();
        }
      }
      ctx.restore();
    }
    ctx.beginPath();
    ctx.moveTo(0, radius - 6);
    ctx.lineTo(13, radius + 6);
    ctx.lineTo(0, radius + 18);
    ctx.lineTo(-13, radius + 6);
    ctx.closePath();
    ctx.fill();
  };

  const drawCrown = (yPos: number, s = 1.0): void => {
    ctx.save();
    ctx.translate(0, yPos);
    ctx.scale(s, s);
    ctx.beginPath();
    ctx.moveTo(-46, 20);
    ctx.lineTo(-56, -20);
    ctx.lineTo(-24, 2);
    ctx.lineTo(0, -36);
    ctx.lineTo(24, 2);
    ctx.lineTo(56, -20);
    ctx.lineTo(46, 20);
    ctx.closePath();
    ctx.fill();
    ctx.fillRect(-48, 24, 96, 11);
    for (const [px, py, pr] of [
      [-56, -25, 6.2],
      [0, -42, 7.8],
      [56, -25, 6.2],
    ] as const) {
      ctx.beginPath();
      ctx.arc(px, py, pr, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.restore();
  };

  const drawStarburst = (
    yPos: number,
    rays: number,
    longR: number,
    shortR: number,
    longW: number,
    shortW: number,
    centerR: number,
  ): void => {
    ctx.save();
    ctx.translate(0, yPos);
    for (let i = 0; i < rays; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI * 2) / rays);
      const isCard = i % 2 === 0;
      const len = isCard ? longR : shortR;
      const wid = isCard ? longW : shortW;
      ctx.beginPath();
      ctx.moveTo(0, -len);
      ctx.lineTo(wid, -wid * 0.5);
      ctx.lineTo(0, 0);
      ctx.lineTo(-wid, -wid * 0.5);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    }
    ctx.beginPath();
    ctx.arc(0, 0, centerR, 0, Math.PI * 2);
    ctx.fill();
    ctx.restore();
  };

  if (emblemType === "lunar-crescent") {
    ctx.lineWidth = 5.5;
    ctx.beginPath();
    ctx.arc(0, 0, 158, -Math.PI * 0.82, Math.PI * 0.82, false);
    ctx.stroke();

    ctx.beginPath();
    ctx.arc(-10, 0, 116, -Math.PI * 0.62, Math.PI * 0.62, true);
    ctx.arc(38, 0, 96, Math.PI * 0.48, -Math.PI * 0.48, false);
    ctx.closePath();
    ctx.fill();

    ctx.save();
    ctx.translate(46, -4);
    drawStarburst(0, 8, 66, 36, 13, 8, 16);
    ctx.restore();

    for (const [sx, sy, sr] of [
      [86, -86, 14],
      [92, 74, 11],
      [-126, -82, 10],
    ] as const) {
      ctx.save();
      ctx.translate(sx, sy);
      drawStarburst(0, 4, sr, sr, sr * 0.34, sr * 0.34, sr * 0.28);
      ctx.restore();
    }
  } else if (emblemType === "relic-star") {
    ctx.lineWidth = 7.0;
    ctx.beginPath();
    ctx.arc(0, 0, 152, 0, Math.PI * 2);
    ctx.stroke();

    ctx.lineWidth = 4.0;
    ctx.beginPath();
    ctx.arc(0, 0, 118, 0, Math.PI * 2);
    ctx.stroke();

    for (let i = 0; i < 8; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI) / 4);
      ctx.beginPath();
      ctx.moveTo(0, -166);
      ctx.lineTo(10, -152);
      ctx.lineTo(0, -138);
      ctx.lineTo(-10, -152);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    }
    drawStarburst(0, 8, 134, 86, 22, 13, 30);
    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.arc(0, 0, 14, 0, Math.PI * 2);
      ctx.fill();
    }
  } else if (emblemType === "sovereign-crown") {
    drawLaurelFrame(154, 6);
    drawCrown(-34, 1.38);
    ctx.save();
    ctx.translate(0, 62);
    ctx.fillStyle = accentColor ?? color;
    ctx.beginPath();
    ctx.moveTo(0, -48);
    ctx.lineTo(36, 0);
    ctx.lineTo(0, 48);
    ctx.lineTo(-36, 0);
    ctx.closePath();
    ctx.fill();
    ctx.strokeStyle = color;
    ctx.lineWidth = 7;
    ctx.stroke();
    ctx.restore();
  } else if (emblemType === "flame-crest") {
    ctx.lineWidth = 6.5;
    ctx.beginPath();
    ctx.arc(0, 6, 154, Math.PI * 0.14, Math.PI * 0.86, false);
    ctx.stroke();
    ctx.beginPath();
    ctx.arc(0, 6, 154, -Math.PI * 0.86, -Math.PI * 0.14, false);
    ctx.stroke();

    ctx.beginPath();
    ctx.moveTo(0, -144);
    ctx.bezierCurveTo(36, -86, 72, -32, 60, 44);
    ctx.bezierCurveTo(50, 96, 24, 128, 0, 138);
    ctx.bezierCurveTo(-24, 128, -50, 96, -60, 44);
    ctx.bezierCurveTo(-72, -32, -36, -86, 0, -144);
    ctx.closePath();
    ctx.fill();

    for (const side of [-1, 1]) {
      ctx.save();
      ctx.scale(side, 1);
      ctx.beginPath();
      ctx.moveTo(58, 96);
      ctx.bezierCurveTo(118, 66, 134, -8, 98, -74);
      ctx.bezierCurveTo(100, -24, 84, 14, 58, 36);
      ctx.closePath();
      ctx.fill();
      ctx.restore();
    }

    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.moveTo(0, -46);
      ctx.bezierCurveTo(22, 2, 26, 48, 0, 86);
      ctx.bezierCurveTo(-26, 48, -22, 2, 0, -46);
      ctx.closePath();
      ctx.fill();
    }
  } else if (emblemType === "nebula-sunburst") {
    ctx.save();
    ctx.rotate(-0.42);
    ctx.lineWidth = 6.5;
    ctx.beginPath();
    ctx.ellipse(0, 0, 156, 62, 0, 0, Math.PI * 2);
    ctx.stroke();
    ctx.rotate(0.84);
    ctx.beginPath();
    ctx.ellipse(0, 0, 156, 62, 0, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();

    drawStarburst(0, 12, 138, 78, 16, 9, 32);
    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.arc(0, 0, 16, 0, Math.PI * 2);
      ctx.fill();
    }
  } else if (emblemType === "astrolabe-star") {
    ctx.lineWidth = 9.0;
    ctx.beginPath();
    ctx.arc(0, 0, 154, 0, Math.PI * 2);
    ctx.stroke();
    ctx.lineWidth = 5.5;
    ctx.beginPath();
    ctx.arc(0, 0, 114, 0, Math.PI * 2);
    ctx.stroke();
    ctx.lineWidth = 5.0;
    ctx.beginPath();
    ctx.arc(0, -18, 88, 0, Math.PI * 2);
    ctx.stroke();

    for (let i = 0; i < 12; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI * 2) / 12);
      ctx.fillRect(-3.5, -162, 7, i % 3 === 0 ? 28 : 16);
      ctx.restore();
    }
    ctx.lineWidth = 5.0;
    ctx.beginPath();
    ctx.moveTo(-150, 0);
    ctx.lineTo(150, 0);
    ctx.moveTo(0, -150);
    ctx.lineTo(0, 150);
    ctx.stroke();

    drawStarburst(0, 8, 92, 54, 16, 10, 24);
    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.arc(0, 0, 12, 0, Math.PI * 2);
      ctx.fill();
    }
  } else if (emblemType === "astral-compass") {
    ctx.lineWidth = 8.5;
    ctx.beginPath();
    ctx.arc(0, 0, 154, 0, Math.PI * 2);
    ctx.stroke();
    ctx.lineWidth = 4.2;
    ctx.beginPath();
    ctx.arc(0, 0, 130, 0, Math.PI * 2);
    ctx.stroke();
    for (let i = 0; i < 16; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI * 2) / 16);
      ctx.fillRect(-3, -154, 6, i % 4 === 0 ? 24 : 12);
      ctx.restore();
    }
    drawStarburst(0, 8, 146, 94, 24, 14, 28);
    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.arc(0, 0, 14, 0, Math.PI * 2);
      ctx.fill();
    }
  } else if (emblemType === "prism-diamond") {
    drawStarburst(0, 8, 154, 96, 12, 7, 18);
    ctx.lineWidth = 7.5;
    ctx.beginPath();
    ctx.moveTo(0, -138);
    ctx.lineTo(96, 0);
    ctx.lineTo(0, 138);
    ctx.lineTo(-96, 0);
    ctx.closePath();
    ctx.stroke();

    ctx.beginPath();
    ctx.moveTo(0, -86);
    ctx.lineTo(58, 0);
    ctx.lineTo(0, 86);
    ctx.lineTo(-58, 0);
    ctx.closePath();
    ctx.fill();

    if (accentColor) {
      ctx.fillStyle = accentColor;
      ctx.beginPath();
      ctx.moveTo(0, -40);
      ctx.lineTo(26, 0);
      ctx.lineTo(0, 40);
      ctx.lineTo(-26, 0);
      ctx.closePath();
      ctx.fill();
    }
  } else {
    drawLaurelFrame(152, 7);
    drawCrown(-112, 0.92);
    drawStarburst(14, 8, 96, 64, 16.5, 11.0, 26);
  }

  ctx.restore();
}

function createReedNormalTexture(track: ResourceTracker): THREE.CanvasTexture | null {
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
        const v = Math.round(128 + 110 * Math.sin((x / 512) * grooves * Math.PI * 2));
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
      ...(reedNormal ? { normalMap: reedNormal, normalScale: new THREE.Vector2(1.0, 0.28) } : {}),
    }),
  );

  const collarMat = track.mat(
    new THREE.MeshStandardMaterial({
      color: coinCfg.collarColor,
      roughness: Math.max(0.16, (coinCfg.rimRoughness ?? 0.26) - 0.06),
      metalness: coinCfg.rimMetalness ?? 0.94,
    }),
  );

  const buildFaceMat = (isHeads: boolean): THREE.MeshPhysicalMaterial => {
    if (!hasDomCanvas()) {
      return track.mat(
        new THREE.MeshPhysicalMaterial({
          color: coinCfg.faceColor,
          roughness: coinCfg.faceRoughness ?? 0.3,
          metalness: coinCfg.faceMetalness ?? 0.2,
          clearcoat: coinCfg.clearcoat ?? 0.55,
        }),
      );
    }

    const buildFaceTextures = (): CoinFaceTextureSet => {
      const S = 384;
      const HS = 256;
      const sc = S / 512;
      const hsc = HS / 512;

      const cC = document.createElement("canvas");
      cC.width = S;
      cC.height = S;
      const cCtx = cC.getContext("2d")!;

      const hC = document.createElement("canvas");
      hC.width = HS;
      hC.height = HS;
      const hCtx = hC.getContext("2d", { willReadFrequently: true })!;

      const mC = document.createElement("canvas");
      mC.width = HS;
      mC.height = HS;
      const mCtx = mC.getContext("2d")!;

      const rC = document.createElement("canvas");
      rC.width = HS;
      rC.height = HS;
      const rCtx = rC.getContext("2d")!;

    const grad = cCtx.createRadialGradient(
      S * 0.44,
      S * 0.42,
      18,
      S * 0.5,
      S * 0.5,
      S * 0.52,
    );
    grad.addColorStop(0, coinCfg.faceInnerColor);
    grad.addColorStop(1, coinCfg.faceColor);
    cCtx.fillStyle = grad;
    cCtx.fillRect(0, 0, S, S);

    const rand = mulberry32(coinCfg.seed);
    if (coinCfg.facePattern === "ember") {
      for (let i = 0; i < 42; i++) {
        cCtx.strokeStyle =
          rand() > 0.45 ? "rgba(255, 118, 28, 0.55)" : "rgba(255, 190, 72, 0.35)";
        cCtx.lineWidth = (1.2 + rand() * 2.2) * sc;
        cCtx.beginPath();
        let px = rand() * S;
        let py = rand() * S;
        cCtx.moveTo(px, py);
        for (let s = 0; s < 5; s++) {
          px += (rand() - 0.5) * 90 * sc;
          py += (rand() - 0.5) * 90 * sc;
          cCtx.lineTo(px, py);
        }
        cCtx.stroke();
      }
    } else if (coinCfg.facePattern === "nebula") {
      for (let i = 0; i < 95; i++) {
        const sx = rand() * S;
        const sy = rand() * S;
        const sr = (1.0 + rand() * 2.6) * sc;
        cCtx.fillStyle =
          rand() > 0.4 ? "rgba(120, 236, 255, 0.72)" : "rgba(255, 224, 130, 0.78)";
        cCtx.beginPath();
        cCtx.arc(sx, sy, sr, 0, Math.PI * 2);
        cCtx.fill();
      }
    } else if (coinCfg.facePattern === "labradorite") {
      for (let i = 0; i < 70; i++) {
        const sx = rand() * S;
        const sy = rand() * S;
        const len = (40 + rand() * 120) * sc;
        cCtx.strokeStyle =
          rand() > 0.45 ? "rgba(8, 12, 16, 0.35)" : "rgba(56, 86, 102, 0.22)";
        cCtx.lineWidth = (1.0 + rand() * 2.0) * sc;
        cCtx.beginPath();
        cCtx.moveTo(sx, sy);
        cCtx.lineTo(sx + Math.cos(-0.45) * len, sy + Math.sin(-0.45) * len);
        cCtx.stroke();
      }
    } else if (coinCfg.facePattern === "ivory") {
      for (let i = 0; i < 70; i++) {
        const x = rand() * S;
        const y = rand() * S;
        const r = (14 + rand() * 44) * sc;
        const g = cCtx.createRadialGradient(x, y, 2, x, y, r);
        g.addColorStop(
          0,
          rand() > 0.5 ? "rgba(205,182,146,0.12)" : "rgba(255,250,238,0.12)",
        );
        g.addColorStop(1, "rgba(205,182,146,0)");
        cCtx.fillStyle = g;
        cCtx.fillRect(x - r, y - r, r * 2, r * 2);
      }
    } else if (coinCfg.facePattern === "marble" || coinCfg.facePattern === "onyx") {
      const isOnyx = coinCfg.facePattern === "onyx";
      for (let i = 0; i < 45; i++) {
        cCtx.strokeStyle = isOnyx
          ? "rgba(218, 180, 96, 0.34)"
          : "rgba(130, 126, 122, 0.26)";
        cCtx.lineWidth = (0.9 + rand() * 1.8) * sc;
        cCtx.beginPath();
        let px = rand() * S;
        let py = rand() * S;
        cCtx.moveTo(px, py);
        for (let s = 0; s < 4; s++) {
          px += (rand() - 0.4) * 85 * sc;
          py += (rand() - 0.4) * 65 * sc;
          cCtx.lineTo(px, py);
        }
        cCtx.stroke();
      }
    }

    hCtx.fillStyle = "#767676";
    hCtx.fillRect(0, 0, HS, HS);

    const baseR = Math.round((coinCfg.faceRoughness ?? 0.32) * 255);
    rCtx.fillStyle = `rgb(${baseR},${baseR},${baseR})`;
    rCtx.fillRect(0, 0, HS, HS);

    const baseM = Math.round((coinCfg.faceMetalness ?? 0.08) * 255);
    mCtx.fillStyle = `rgb(${baseM},${baseM},${baseM})`;
    mCtx.fillRect(0, 0, HS, HS);

    cCtx.save();
    cCtx.scale(sc, sc);
    hCtx.save();
    hCtx.scale(hsc, hsc);
    mCtx.save();
    mCtx.scale(hsc, hsc);
    rCtx.save();
    rCtx.scale(hsc, hsc);

    const cx = 256;
    const cy = 256;
    const rimM = Math.round((coinCfg.rimMetalness ?? 0.92) * 255);
    const rimR = Math.round((coinCfg.rimRoughness ?? 0.24) * 255);
    const embM = Math.round((coinCfg.emblemMetalness ?? 0.88) * 255);
    const embR = Math.round((coinCfg.emblemRoughness ?? 0.24) * 255);

    const drawRing = (
      rad: number,
      lw: number,
      color: string,
      metV: number,
      roughV: number,
    ): void => {
      cCtx.strokeStyle = color;
      cCtx.lineWidth = lw;
      cCtx.beginPath();
      cCtx.arc(cx, cy, rad, 0, Math.PI * 2);
      cCtx.stroke();

      hCtx.strokeStyle = "#f0f0f0";
      hCtx.lineWidth = lw + 2;
      hCtx.beginPath();
      hCtx.arc(cx, cy, rad, 0, Math.PI * 2);
      hCtx.stroke();

      mCtx.strokeStyle = `rgb(${metV},${metV},${metV})`;
      mCtx.lineWidth = lw + 1;
      mCtx.beginPath();
      mCtx.arc(cx, cy, rad, 0, Math.PI * 2);
      mCtx.stroke();

      rCtx.strokeStyle = `rgb(${roughV},${roughV},${roughV})`;
      rCtx.lineWidth = lw + 1;
      rCtx.beginPath();
      rCtx.arc(cx, cy, rad, 0, Math.PI * 2);
      rCtx.stroke();
    };

    drawRing(236, 22, coinCfg.collarColor, rimM, rimR);
    drawRing(206, 4.5, coinCfg.innerRingColor, embM, embR);

    if (isHeads) {
      cCtx.save();
      cCtx.globalAlpha = 0.48;
      drawThemedHeadsEmblem(
        cCtx,
        coinCfg.headsEmblem,
        cx + 3.0,
        cy + 4.0,
        coinCfg.emblemShadow ?? "rgba(4,6,10,0.68)",
        null,
        1.012,
      );
      cCtx.restore();

      drawThemedHeadsEmblem(
        cCtx,
        coinCfg.headsEmblem,
        cx,
        cy,
        coinCfg.emblemColor,
        coinCfg.emblemAccent ?? null,
        1.0,
      );
      drawThemedHeadsEmblem(hCtx, coinCfg.headsEmblem, cx, cy, "#cfcfcf", "#dfdfdf", 1.02);
      drawThemedHeadsEmblem(hCtx, coinCfg.headsEmblem, cx, cy, "#ffffff", "#ffffff", 1.0);
      drawThemedHeadsEmblem(
        mCtx,
        coinCfg.headsEmblem,
        cx,
        cy,
        `rgb(${embM},${embM},${embM})`,
        `rgb(${embM},${embM},${embM})`,
        1.0,
      );
      drawThemedHeadsEmblem(
        rCtx,
        coinCfg.headsEmblem,
        cx,
        cy,
        `rgb(${embR},${embR},${embR})`,
        `rgb(${embR},${embR},${embR})`,
        1.0,
      );
    } else {
      // TAILS: Canonical upright Spellwake Flame Emblem
      cCtx.save();
      cCtx.globalAlpha = 0.5;
      drawSpellwakeLogoVector(
        cCtx,
        cx + 3.0,
        cy + 4.0,
        4.15,
        coinCfg.emblemShadow ?? "rgba(4,6,10,0.68)",
      );
      cCtx.restore();
      drawSpellwakeLogoVector(cCtx, cx, cy, 4.15, coinCfg.emblemColor);

      hCtx.save();
      hCtx.globalAlpha = 0.65;
      drawSpellwakeLogoVector(hCtx, cx, cy, 4.25, "#ffffff");
      hCtx.globalAlpha = 1.0;
      drawSpellwakeLogoVector(hCtx, cx, cy, 4.15, "#ffffff");
      hCtx.restore();

      drawSpellwakeLogoVector(mCtx, cx, cy, 4.15, `rgb(${embM},${embM},${embM})`);
      drawSpellwakeLogoVector(rCtx, cx, cy, 4.15, `rgb(${embR},${embR},${embR})`);
    }

      cCtx.restore();
      hCtx.restore();
      mCtx.restore();
      rCtx.restore();

      return {
        map: makeCanvasTexture(cC, true),
        normalMap: heightCanvasToNormalTexture(hC, 4.2),
        metalnessMap: makeCanvasTexture(mC, false),
        roughnessMap: makeCanvasTexture(rC, false),
      };
    };

    const acquiredCoinFace = coinFaceCache.acquire(
      `${JSON.stringify(coinCfg)}:${isHeads ? "H" : "T"}`,
      buildFaceTextures,
      disposeCoinFaceTextureSet,
    );
    track.onDispose(acquiredCoinFace.release);
    const faceTex = acquiredCoinFace.value;

    const mat = track.mat(
      new THREE.MeshPhysicalMaterial({
        map: faceTex.map,
        normalMap: faceTex.normalMap,
        normalScale: new THREE.Vector2(1.1, 1.1),
        metalnessMap: faceTex.metalnessMap,
        metalness: 1.0,
        roughnessMap: faceTex.roughnessMap,
        roughness: 1.0,
        clearcoat: coinCfg.clearcoat ?? 0.55,
        clearcoatRoughness: coinCfg.clearcoatRoughness ?? 0.14,
        emissive: new THREE.Color(coinCfg.emissiveColor ?? "#000000"),
        emissiveIntensity: coinCfg.emissiveIntensity ?? 0.0,
        iridescence: coinCfg.iridescence ?? 0.0,
        iridescenceIOR: coinCfg.iridescenceIOR ?? 1.54,
        iridescenceThicknessRange: coinCfg.iridescenceThicknessRange ?? [200, 520],
      }),
    );

    if (coinCfg.shader === "moonstone") applyMoonstoneAdularescenceShader(mat);
    else if (coinCfg.shader === "labradorite") applyLabradoriteShader(mat);
    else if (coinCfg.shader === "dichroic") applyDichroicShader(mat, 0.92);

    return mat;
  };

  const headsMat = buildFaceMat(true);
  const tailsMat = buildFaceMat(false);
  const coinGeo = track.geo(createDoubleSidedCoinGeometry(coinR, coinThick, 64));
  const coinMesh = new THREE.Mesh(coinGeo, [rimMat, headsMat, tailsMat]);
  coinMesh.castShadow = true;
  coinMesh.receiveShadow = true;
  flipPivot.add(coinMesh);

  const collarGeo = track.geo(
    new THREE.TorusGeometry(coinR - 0.012 * (coinR / 0.42), 0.018 * (coinR / 0.42), 12, 64),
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
    const e1 = new THREE.Vector3().subVectors(verts[face[1]!]!, verts[face[0]!]!);
    const e2 = new THREE.Vector3().subVectors(verts[face[2]!]!, verts[face[0]!]!);
    const normal = new THREE.Vector3().crossVectors(e1, e2);
    // Keep face[0] fixed as the canonical "up" apex (e.g. kite pole on d10)
    // while reversing the remaining vertices when flipping winding.
    return normal.dot(center) < 0 ? [face[0]!, ...face.slice(1).reverse()] : [...face];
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
  const eqY = radius * 0.12;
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
    const ref = verts[incident[0]!]!.clone().sub(axis.clone().multiplyScalar(verts[incident[0]!]!.dot(axis))).normalize();
    const ortho = new THREE.Vector3().crossVectors(axis, ref).normalize();
    incident.sort((a, b) => {
      const va = verts[a]!;
      const vb = verts[b]!;
      return Math.atan2(va.dot(ortho), va.dot(ref)) - Math.atan2(vb.dot(ortho), vb.dot(ref));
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
    const e1 = new THREE.Vector3().subVectors(verts[face[1]!]!, verts[face[0]!]!);
    const e2 = new THREE.Vector3().subVectors(verts[face[2]!]!, verts[face[0]!]!);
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
    const num = faceNumbers[fIdx] ?? ((fIdx % 20) + 1);
    const tile = Math.max(0, Math.min(19, num - 1));
    const col = tile % cols;
    const row = Math.floor(tile / cols);
    const u0 = col / cols;
    const vTop = 1 - row / rows;

    const up = new THREE.Vector3().subVectors(fi.pts[0]!, fi.center).normalize();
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
      pushTri(p0a, p0b, p1b, f0.normal, f0.normal, f1.normal, blankUV, blankUV, blankUV);
      pushTri(p0a, p1b, p1a, f0.normal, f1.normal, f1.normal, blankUV, blankUV, blankUV);
    } else {
      pushTri(p0a, p1b, p0b, f0.normal, f1.normal, f0.normal, blankUV, blankUV, blankUV);
      pushTri(p0a, p1a, p1b, f0.normal, f1.normal, f1.normal, blankUV, blankUV, blankUV);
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
      return Math.atan2(da.dot(ortho), da.dot(ref)) - Math.atan2(db.dot(ortho), db.dot(ref));
    });
    const capCenter = new THREE.Vector3();
    for (const c of cornerPts) capCenter.add(c.pt);
    capCenter.multiplyScalar(1 / cornerPts.length);
    for (let i = 0; i < cornerPts.length; i++) {
      const c0 = cornerPts[i]!;
      const c1 = cornerPts[(i + 1) % cornerPts.length]!;
      pushTri(capCenter, c0.pt, c1.pt, vNorm, c0.n, c1.n, blankUV, blankUV, blankUV);
    }
  }

  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
  geo.setAttribute("normal", new THREE.Float32BufferAttribute(normals, 3));
  geo.setAttribute("uv", new THREE.Float32BufferAttribute(uvs, 2));
  return geo;
}

function parseBorderPatinaColor(css: string): { color: THREE.Color; opacity: number } {
  const m = css.match(
    /rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/i,
  );
  if (m) {
    const r = Math.min(255, Math.max(0, Number(m[1]))) / 255;
    const g = Math.min(255, Math.max(0, Number(m[2]))) / 255;
    const b = Math.min(255, Math.max(0, Number(m[3]))) / 255;
    const a = m[4] !== undefined ? Math.min(1, Math.max(0, Number(m[4]))) : 1;
    return { color: new THREE.Color().setRGB(r, g, b, THREE.SRGBColorSpace), opacity: a };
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

    const e1 = new THREE.Vector3().subVectors(verts[face[1]!]!, verts[face[0]!]!);
    const e2 = new THREE.Vector3().subVectors(verts[face[2]!]!, verts[face[0]!]!);
    const normal = new THREE.Vector3().crossVectors(e1, e2).normalize();
    if (normal.dot(center) < 0) normal.negate();

    const insetPts = face.map((idx) => verts[idx]!.clone().lerp(center, faceInset));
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
          o0.x, o0.y, o0.z, o1.x, o1.y, o1.z, i1.x, i1.y, i1.z,
          o0.x, o0.y, o0.z, i1.x, i1.y, i1.z, i0.x, i0.y, i0.z,
        );
      } else {
        positions.push(
          o0.x, o0.y, o0.z, i1.x, i1.y, i1.z, o1.x, o1.y, o1.z,
          o0.x, o0.y, o0.z, i0.x, i0.y, i0.z, i1.x, i1.y, i1.z,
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

function buildHollowMetalPolyhedronCage(
  topo: PolyhedronTopology,
  primaryMat: THREE.Material,
  trimMat: THREE.Material,
  track: ResourceTracker,
): THREE.Group {
  const group = new THREE.Group();
  const { verts, faces } = topo;
  const edgeSet = new Set<string>();
  const strutR = 0.028;
  const upY = new THREE.Vector3(0, 1, 0);

  for (const face of faces) {
    for (let i = 0; i < face.length; i++) {
      const a = face[i]!;
      const b = face[(i + 1) % face.length]!;
      const key = `${Math.min(a, b)}:${Math.max(a, b)}`;
      if (edgeSet.has(key)) continue;
      edgeSet.add(key);
      const va = verts[a]!;
      const vb = verts[b]!;
      const len = va.distanceTo(vb);
      const strutGeo = track.geo(new THREE.CylinderGeometry(strutR, strutR, len, 6, 1));
      const mesh = new THREE.Mesh(strutGeo, primaryMat);
      mesh.position.addVectors(va, vb).multiplyScalar(0.5);
      mesh.quaternion.setFromUnitVectors(upY, new THREE.Vector3().subVectors(vb, va).normalize());
      group.add(mesh);
    }
  }
  const bossGeo = track.geo(new THREE.OctahedronGeometry(strutR * 1.55, 0));
  for (const v of verts) {
    const boss = new THREE.Mesh(bossGeo, trimMat);
    boss.position.copy(v);
    group.add(boss);
  }
  return group;
}

// =============================================================================
// 8. REUSABLE 3D DICE SET ASSEMBLY BUILDER (FOR BOTH PICKER & MATCH TABLETOP)
// =============================================================================

export type BuildDice3DAssemblyOptions = {
  includeD6?: boolean;
  includeCoin?: boolean;
  /** Build the full 7-piece tabletop set (d20, d12, d10, d8, d6, d4, d2 coin). */
  includePolyhedralSet?: boolean;
  d20Radius?: number;
  d6HalfSize?: number;
  coinRadius?: number;
  includeLights?: boolean;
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
  animate(
    t: number,
    d20WorldQuat?: THREE.Quaternion,
    d6WorldQuat?: THREE.Quaternion,
  ): void;
  dispose(): void;
};

const SHARED_D20_HERO_QUAT = computeD20HeroQuaternion(getIcosahedronTopology(0.86));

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
    includeLights = true,
  } = options;

  const track = createResourceTracker();
  const scale20 = d20Radius / 0.86;
  const scale6 = d6HalfSize / 0.39;
  const domReady = hasDomCanvas();

  const d20 = new THREE.Group();
  let d12: THREE.Group | undefined;
  let d10: THREE.Group | undefined;
  let d8: THREE.Group | undefined;
  let d6: THREE.Group | undefined;
  let d4: THREE.Group | undefined;
  const animators: ((
    t: number,
    d20WorldQuat?: THREE.Quaternion,
    d6WorldQuat?: THREE.Quaternion,
  ) => void)[] = [];

  if (spec.cage) {
    const c = spec.cage;
    const primaryMat = track.mat(
      new THREE.MeshStandardMaterial({
        color: new THREE.Color(c.primaryColorHex),
        metalness: c.primaryMetalness,
        roughness: c.primaryRoughness,
      }),
    );
    const trimMat = track.mat(
      new THREE.MeshStandardMaterial({
        color: new THREE.Color(c.trimColorHex),
        metalness: c.trimMetalness,
        roughness: c.trimRoughness,
      }),
    );

    d20.add(
      buildHollowMetalD20Cage(
        d20Radius,
        primaryMat,
        trimMat,
        c.badgeStyle,
        c.face20Emblem,
        c.face20Accent,
        track,
      ),
    );
    if (includeD6) {
      d6 = new THREE.Group();
      d6.add(buildHollowMetalD6Cage(d6HalfSize, primaryMat, trimMat, track));
    }
    if (includePolyhedralSet) {
      d12 = buildHollowMetalPolyhedronCage(getD12Topology(0.5 * scale20), primaryMat, trimMat, track);
      d10 = buildHollowMetalPolyhedronCage(getD10Topology(0.48 * scale20), primaryMat, trimMat, track);
      d8 = buildHollowMetalPolyhedronCage(getD8Topology(0.48 * scale20), primaryMat, trimMat, track);
      d4 = buildHollowMetalPolyhedronCage(getD4Topology(0.44 * scale20), primaryMat, trimMat, track);
    }

    if (c.coreKind === "ruby") {
      const rubyMat = track.mat(createRubyCoreMaterial());
      const ruby20 = new THREE.Mesh(
        track.geo(new THREE.OctahedronGeometry(0.45 * scale20, 1)),
        rubyMat,
      );
      ruby20.scale.set(0.92, 1.12, 0.92);
      d20.add(ruby20);

      let ruby6: THREE.Mesh | undefined;
      if (d6) {
        ruby6 = new THREE.Mesh(
          track.geo(new THREE.OctahedronGeometry(0.22 * scale6, 1)),
          rubyMat,
        );
        d6.add(ruby6);
      }

      animators.push((t) => {
        ruby20.rotation.set(t * 1.0, t * 2.0, t * 1.0);
        if (ruby6) ruby6.rotation.set(-t * 2.0, t * 1.0, t * 2.0);
      });
    } else {
      const astro20 = createAstrolabeMechanism(scale20, 3, c.coreKind, track);
      d20.add(astro20.group);
      const astro6 = d6
        ? createAstrolabeMechanism(scale6, 2, c.coreKind, track)
        : undefined;
      if (d6 && astro6) d6.add(astro6.group);

      animators.push((t) => {
        const r20 = astro20.rings;
        r20[0]!.rotation.set(t * 1.0, t * 1.0, 0);
        r20[1]!.rotation.set(-t * 2.0, 0, t * 1.0);
        r20[2]!.rotation.set(t * 1.0, -t * 3.0, t * 2.0);
        astro20.star.rotation.set(t * 2.0, t * 3.0, 0);
        if (astro6) {
          const r6 = astro6.rings;
          r6[0]!.rotation.set(t * 2.0, -t * 1.0, 0);
          r6[1]!.rotation.set(-t * 1.0, t * 2.0, t * 1.0);
          astro6.star.rotation.set(-t * 2.0, t * 2.0, 0);
        }
      });
    }

    if (includeLights) {
      d20.add(new THREE.PointLight(c.pointLightHex, c.pointLightIntensity, 2.2, 1.6));
    }
  } else {
    const atlasCfg = spec.atlas!;
    const matCfg = spec.material ?? {};
    const d20Inset = matCfg.gemBevel ? 0.132 : 0.115;
    const d20Geo = track.geo(createBeveledD20Geometry(d20Radius, d20Inset));
    const d6Geo = includeD6
      ? track.geo(
          createBeveledD6Geometry(d6HalfSize, matCfg.gemBevel ? 0.17 : 0.15),
        )
      : null;

    const atlasKey = domReady ? JSON.stringify(atlasCfg) : "";
    const acquired20 = domReady
      ? d20AtlasCache.acquire(
          atlasKey,
          () => createD20AtlasSet(atlasCfg),
          disposeDiceAtlasSet,
        )
      : null;
    const acquired6 =
      domReady && includeD6
        ? d6AtlasCache.acquire(
            atlasKey,
            () => createD6AtlasSet(atlasCfg),
            disposeDiceAtlasSet,
          )
        : null;
    if (acquired20) track.onDispose(acquired20.release);
    if (acquired6) track.onDispose(acquired6.release);
    const a20 = acquired20 ? acquired20.value : null;
    const a6 = acquired6 ? acquired6.value : null;

    const buildMat = (a: DiceAtlasSet | null): THREE.MeshPhysicalMaterial => {
      const m = track.mat(
        new THREE.MeshPhysicalMaterial({
          ...(a
            ? {
                map: a.map,
                normalMap: a.normalMap,
                normalScale: new THREE.Vector2(
                  spec.archetype === "living-flame" || spec.archetype === "liquid-core"
                    ? 1.05
                    : 1.25,
                  spec.archetype === "living-flame" || spec.archetype === "liquid-core"
                    ? 1.05
                    : 1.25,
                ),
                roughnessMap: a.roughnessMap,
                metalnessMap: a.metalnessMap,
                ...(matCfg.transmission !== undefined
                  ? { transmissionMap: a.transmissionMap }
                  : {}),
                roughness: 1.0,
                metalness: 1.0,
              }
            : {
                color: new THREE.Color(atlasCfg.baseColor),
                roughness: atlasCfg.baseRoughness,
                metalness: atlasCfg.baseMetalness,
              }),
          clearcoat: matCfg.clearcoat ?? 0.5,
          clearcoatRoughness: matCfg.clearcoatRoughness ?? 0.16,
          ...(matCfg.emissiveHex
            ? {
                emissive: new THREE.Color(matCfg.emissiveHex),
                ...(matCfg.emissiveUseMap && a ? { emissiveMap: a.map } : {}),
                emissiveIntensity: matCfg.emissiveIntensity ?? 0.4,
              }
            : {}),
          ...(matCfg.sheen !== undefined
            ? {
                sheen: matCfg.sheen,
                sheenRoughness: matCfg.sheenRoughness ?? 0.28,
                sheenColor: new THREE.Color(matCfg.sheenColorHex ?? 0x7cd4ff),
              }
            : {}),
          ...(matCfg.iridescence !== undefined
            ? {
                iridescence: matCfg.iridescence,
                iridescenceIOR: matCfg.iridescenceIOR ?? 1.54,
                iridescenceThicknessRange:
                  matCfg.iridescenceThicknessRange ?? [180, 460],
              }
            : {}),
          ...(matCfg.transmission !== undefined
            ? {
                transmission: matCfg.transmission,
                ior: matCfg.ior ?? 1.5,
                thickness: matCfg.thickness ?? 1.0,
                attenuationColor: new THREE.Color(
                  matCfg.attenuationColorHex ?? 0x0c3478,
                ),
                attenuationDistance: matCfg.attenuationDistance ?? 2.0,
              }
            : {}),
          ...(matCfg.envMapIntensity !== undefined
            ? { envMapIntensity: matCfg.envMapIntensity }
            : {}),
        }),
      );

      if (spec.archetype === "moonstone") applyMoonstoneAdularescenceShader(m);
      else if (spec.archetype === "labradorite") applyLabradoriteShader(m);
      else if (spec.archetype === "dichroic") applyDichroicShader(m, 1.05);

      return m;
    };

    const borderPatinaMat = atlasCfg.borderPatina
      ? (() => {
          const parsed = parseBorderPatinaColor(atlasCfg.borderPatina);
          return track.mat(
            new THREE.MeshStandardMaterial({
              color: parsed.color,
              opacity: parsed.opacity,
              transparent: true,
              roughness: 0.34,
              metalness: 0.65,
              depthWrite: false,
              polygonOffset: true,
              polygonOffsetFactor: -1,
              polygonOffsetUnits: -1,
            }),
          );
        })()
      : null;

    const d20Mat = buildMat(a20);
    const shell20 = new THREE.Mesh(d20Geo, d20Mat);
    shell20.castShadow = true;
    shell20.receiveShadow = true;
    d20.add(shell20);
    if (borderPatinaMat) {
      const ico = getIcosahedronTopology(d20Radius);
      const border20 = new THREE.Mesh(
        track.geo(createFaceBorderPatinaGeometry(ico.verts, ico.faces, d20Inset)),
        borderPatinaMat,
      );
      d20.add(border20);
    }

    if (includeD6 && d6Geo) {
      d6 = new THREE.Group();
      const shell6 = new THREE.Mesh(d6Geo, buildMat(a6));
      shell6.castShadow = true;
      shell6.receiveShadow = true;
      d6.add(shell6);
    }

    if (includePolyhedralSet) {
      const polyInset = matCfg.gemBevel ? 0.145 : 0.125;
      const makePoly = (topo: PolyhedronTopology): THREE.Group => {
        const g = new THREE.Group();
        const mesh = new THREE.Mesh(
          track.geo(createBeveledPolyhedronGeometry(topo, polyInset)),
          d20Mat,
        );
        mesh.castShadow = true;
        mesh.receiveShadow = true;
        g.add(mesh);
        if (borderPatinaMat) {
          g.add(
            new THREE.Mesh(
              track.geo(createFaceBorderPatinaGeometry(topo.verts, topo.faces, polyInset)),
              borderPatinaMat,
            ),
          );
        }
        return g;
      };
      d12 = makePoly(getD12Topology(0.5 * scale20));
      d10 = makePoly(getD10Topology(0.48 * scale20));
      d8 = makePoly(getD8Topology(0.48 * scale20));
      d4 = makePoly(getD4Topology(0.44 * scale20));
    }

    if (spec.archetype === "living-flame") {
      const flame20 = createLivingFlameCore(0.95 * scale20, track);
      d20.add(flame20.group);
      const fireLight = includeLights
        ? new THREE.PointLight(0xff5a0c, 0.75, 2.2, 1.8)
        : null;
      if (fireLight) d20.add(fireLight);

      const flame6 = d6 ? createLivingFlameCore(0.5 * scale6, track) : undefined;
      if (d6 && flame6) d6.add(flame6.group);

      const qInv = new THREE.Quaternion();
      animators.push((t, d20WorldQuat, d6WorldQuat) => {
        flame20.phaseUniform.value = t;
        flame20.updateEmbers(t);
        if (d20WorldQuat) {
          qInv.copy(d20WorldQuat).invert();
          flame20.group.quaternion.copy(qInv);
        }
        if (flame6) {
          flame6.phaseUniform.value = t;
          flame6.updateEmbers(t);
          if (d6WorldQuat) {
            qInv.copy(d6WorldQuat).invert();
            flame6.group.quaternion.copy(qInv);
          }
        }
        if (fireLight) {
          fireLight.intensity =
            0.8 + Math.sin(t * 3.0) * 0.22 + Math.cos(t * 5.0) * 0.12;
        }
      });
    } else if (spec.archetype === "liquid-core") {
      const lc = spec.liquidCore ?? {
        heartColor: [0.55, 1.55, 1.95] as [number, number, number],
        pointLightHex: 0x28c8ff,
        pointLightIntensity: 1.5,
      };
      const core20 = createStormglassLiquidCore(0.95 * scale20, lc.heartColor, track);
      d20.add(core20.group);
      if (includeLights) {
        d20.add(new THREE.PointLight(lc.pointLightHex, lc.pointLightIntensity, 2.2, 1.6));
      }

      const core6 = d6
        ? createStormglassLiquidCore(0.47 * scale6, lc.heartColor, track)
        : undefined;
      if (d6 && core6) d6.add(core6.group);

      animators.push((t) => {
        core20.phaseUniform.value = t;
        core20.group.rotation.y = -t * 1.0;
        core20.group.rotation.z = Math.sin(t) * 0.25;
        core20.updateFlakes(t);
        if (core6) {
          core6.phaseUniform.value = t;
          core6.group.rotation.y = t * 1.0;
          core6.updateFlakes(t);
        }
      });
    } else if (includeLights && matCfg.pointLightHex !== undefined) {
      d20.add(
        new THREE.PointLight(
          matCfg.pointLightHex,
          matCfg.pointLightIntensity ?? 1.4,
          2.4,
          1.6,
        ),
      );
    }
  }

  const coin = includeCoin
    ? buildThemedD2Coin(spec.coin, coinRadius, track)
    : undefined;

  return {
    spec,
    d20,
    ...(d12 ? { d12 } : {}),
    ...(d10 ? { d10 } : {}),
    ...(d8 ? { d8 } : {}),
    ...(d6 ? { d6 } : {}),
    ...(d4 ? { d4 } : {}),
    ...(coin ? { coin } : {}),
    heroD20Quat: SHARED_D20_HERO_QUAT.clone(),
    animate(t, d20WorldQuat, d6WorldQuat) {
      for (const fn of animators) fn(t, d20WorldQuat, d6WorldQuat);
    },
    dispose() {
      track.disposeAll();
    },
  };
}

// =============================================================================
// 9. INTERACTIVE 3D STUDIO PREVIEW MOUNT (COSMETICS PICKER / SHOP / DEFAULTS)
// =============================================================================

export type MountCosmeticDice3DOptions = {
  container: HTMLElement;
  spec: CosmeticDice3DSpec;
  autoRotate?: boolean;
  height?: number;
  coinSide?: "heads" | "tails";
  /** Render the circular floor plinth beneath the dice. Default true. */
  showPedestal?: boolean;
};

export type CosmeticDice3DHandle = {
  setAutoRotate(enabled: boolean): void;
  setCoinSide(side: "heads" | "tails"): void;
  flipCoin(): void;
  dispose(): void;
};

function createPlinthMesh(
  glowHex: string,
  track: ResourceTracker,
): THREE.Mesh {
  const c = document.createElement("canvas");
  c.width = 256;
  c.height = 256;
  const ctx = c.getContext("2d")!;
  const cx = 128;
  const cy = 128;

  const col = new THREE.Color(glowHex);
  const r = Math.round(col.r * 255);
  const g = Math.round(col.g * 255);
  const b = Math.round(col.b * 255);

  const grad = ctx.createRadialGradient(cx, cy, 8, cx, cy, 122);
  grad.addColorStop(0, `rgba(${r},${g},${b},0.34)`);
  grad.addColorStop(0.38, `rgba(${r},${g},${b},0.14)`);
  grad.addColorStop(0.66, "rgba(5, 8, 13, 0.42)");
  grad.addColorStop(1, "rgba(5, 8, 13, 0.0)");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, 256, 256);

  ctx.strokeStyle = "rgba(215, 183, 124, 0.46)";
  ctx.lineWidth = 1.9;
  ctx.beginPath();
  ctx.arc(cx, cy, 98, 0, Math.PI * 2);
  ctx.stroke();

  ctx.strokeStyle = "rgba(205, 196, 176, 0.17)";
  ctx.lineWidth = 1.1;
  ctx.beginPath();
  ctx.arc(cx, cy, 74, 0, Math.PI * 2);
  ctx.stroke();

  const tex = track.tex(makeCanvasTexture(c, true));
  const mesh = new THREE.Mesh(
    track.geo(new THREE.PlaneGeometry(3.2, 3.2)),
    track.mat(
      new THREE.MeshBasicMaterial({
        map: tex,
        transparent: true,
        depthWrite: false,
      }),
    ),
  );
  mesh.rotation.x = -Math.PI / 2;
  return mesh;
}

/**
 * Mount a live interactive WebGL2 3D dice showcase (chamfered D20 + chamfered D6 +
 * double-sided D2 Coin) into a DOM container with OrbitControls and full cleanup.
 */
export function mountCosmeticDice3D(
  options: MountCosmeticDice3DOptions,
): CosmeticDice3DHandle {
  const { container, spec } = options;
  const height = options.height ?? 320;
  let autoRotate = options.autoRotate ?? true;
  let coinTargetSide = options.coinSide === "tails" ? 1 : 0;
  let coinFlipProgress = coinTargetSide;
  let disposed = false;

  let curWidth = Math.max(160, container.clientWidth || 320);
  let curHeight = Math.max(160, container.clientHeight || height);
  const displayCanvas = document.createElement("canvas");
  displayCanvas.style.display = "block";
  displayCanvas.style.width = "100%";
  displayCanvas.style.height = "100%";
  displayCanvas.style.touchAction = "none";

  container.innerHTML = "";
  container.appendChild(displayCanvas);

  const scene = new THREE.Scene();
  const sharedEnv = sharedWebGLStudio.getEnvironment("dice");
  if (sharedEnv) scene.environment = sharedEnv;

  const camera = new THREE.PerspectiveCamera(
    34,
    curWidth / curHeight,
    0.1,
    50,
  );
  const fullBleed = options.showPedestal === false;
  const computeDiceCameraZ = (aspect: number): number => {
    if (!fullBleed) return 6.2;
    const halfTanV = Math.tan(THREE.MathUtils.degToRad(34 / 2));
    const effAspect = Math.min(Math.max(aspect, 0.55), 1.15);
    return Math.max(7.6, 2.35 / (halfTanV * effAspect) + 1.25);
  };
  camera.position.set(0, 1.45, computeDiceCameraZ(curWidth / curHeight));

  const controls = new OrbitControls(camera, displayCanvas);
  controls.enableDamping = true;
  controls.dampingFactor = 0.08;
  controls.enablePan = false;
  controls.minDistance = 3.2;
  controls.maxDistance = 18.0;
  controls.target.set(0, fullBleed ? -0.26 : -0.08, 0);
  controls.update();

  // Studio 3-point lighting matching the workbench
  const keyLight = new THREE.DirectionalLight(0xfff1dc, 2.1);
  keyLight.position.set(4.5, 6.0, 5.2);
  scene.add(keyLight);

  const rimLight = new THREE.DirectionalLight(0x8ec4ff, 1.4);
  rimLight.position.set(-5.0, 3.6, -4.5);
  scene.add(rimLight);

  const underLight = new THREE.DirectionalLight(0xd4b36a, 0.45);
  underLight.position.set(0, -4.5, 2.5);
  scene.add(underLight);

  const sceneTrack = createResourceTracker();
  if (options.showPedestal !== false) {
    const plinth = createPlinthMesh(spec.glowHex, sceneTrack);
    plinth.position.set(0, -1.08, 0);
    scene.add(plinth);
  }

  const built = buildDice3DAssembly(spec, {
    includeD6: true,
    includeCoin: true,
    includePolyhedralSet: true,
    d20Radius: 0.74,
    d6HalfSize: 0.33,
    coinRadius: 0.38,
    includeLights: true,
  });

  const d20Pivot = new THREE.Group();
  d20Pivot.position.set(0, 0.28, -0.16);
  d20Pivot.add(built.d20);
  scene.add(d20Pivot);

  const d12Pivot = new THREE.Group();
  d12Pivot.position.set(-1.26, 0.24, -0.36);
  if (built.d12) d12Pivot.add(built.d12);
  scene.add(d12Pivot);

  const d10Pivot = new THREE.Group();
  d10Pivot.position.set(1.24, 0.22, -0.36);
  if (built.d10) d10Pivot.add(built.d10);
  scene.add(d10Pivot);

  const d8Pivot = new THREE.Group();
  d8Pivot.position.set(-1.18, -0.44, 0.44);
  if (built.d8) d8Pivot.add(built.d8);
  scene.add(d8Pivot);

  const d6Pivot = new THREE.Group();
  d6Pivot.position.set(1.16, -0.42, 0.44);
  if (built.d6) d6Pivot.add(built.d6);
  scene.add(d6Pivot);

  const d4Pivot = new THREE.Group();
  d4Pivot.position.set(-0.44, -0.64, 0.98);
  if (built.d4) d4Pivot.add(built.d4);
  scene.add(d4Pivot);

  const coinPivot = new THREE.Group();
  coinPivot.position.set(0.48, -0.64, 0.94);
  if (built.coin) {
    built.coin.rotation.set(1.22, -0.22, 0.05);
    coinPivot.add(built.coin);
  }
  scene.add(coinPivot);

  const qYaw = new THREE.Quaternion();
  const qPitch = new THREE.Quaternion();
  const qRoll = new THREE.Quaternion();
  const axisY = new THREE.Vector3(0, 1, 0);
  const axisX = new THREE.Vector3(1, 0, 0);
  const axisZ = new THREE.Vector3(0, 0, 1);

  const T_HERO = (18 / 90) * Math.PI * 2;
  let phase = T_HERO;

  const applyFrame = (t: number): void => {
    const delta = t - T_HERO;
    qYaw.setFromAxisAngle(axisY, delta);
    qPitch.setFromAxisAngle(axisX, Math.sin(delta) * 0.22);
    qRoll.setFromAxisAngle(axisZ, Math.sin(delta * 2.0) * 0.07);
    d20Pivot.quaternion
      .copy(qYaw)
      .multiply(qPitch)
      .multiply(qRoll)
      .multiply(built.heroD20Quat);
    d20Pivot.position.y = 0.28 + Math.sin(t) * 0.038;

    d12Pivot.rotation.set(
      0.34 + Math.sin(delta * 0.8 + 0.5) * 0.24,
      0.48 + delta * 0.72,
      -0.14 + Math.cos(delta * 0.9) * 0.1,
    );
    d12Pivot.position.y = 0.24 + Math.sin(t + 1.4) * 0.03;

    d10Pivot.rotation.set(
      0.28 + Math.cos(delta * 0.85) * 0.22,
      -0.42 - delta * 0.78,
      0.16 + Math.sin(delta * 0.75) * 0.1,
    );
    d10Pivot.position.y = 0.22 + Math.cos(t + 0.8) * 0.03;

    d8Pivot.rotation.set(
      0.32 + Math.sin(delta * 0.9 + 1.1) * 0.26,
      0.62 + delta * 0.85,
      -0.2 + Math.cos(delta * 0.8) * 0.12,
    );
    d8Pivot.position.y = -0.44 + Math.sin(t + 2.2) * 0.028;

    d6Pivot.rotation.set(
      0.42 + Math.sin(delta) * 0.32,
      -0.55 - delta * 0.9,
      0.18 + Math.cos(delta) * 0.14,
    );
    d6Pivot.position.y = -0.42 + Math.cos(t) * 0.028;

    d4Pivot.rotation.set(
      0.22 + Math.cos(delta * 0.7) * 0.18,
      0.38 + delta * 0.68,
      -0.12 + Math.sin(delta * 0.8) * 0.1,
    );
    d4Pivot.position.y = -0.64 + Math.sin(t + 0.6) * 0.024;

    const clamped = Math.max(0, Math.min(1, coinFlipProgress));
    const eased = clamped * clamped * (3 - 2 * clamped);
    const liftY = Math.sin(eased * Math.PI) * 0.26;
    if (built.coin) {
      const fp = built.coin.userData.flipPivot as THREE.Group | undefined;
      if (fp) fp.rotation.z = eased * Math.PI;
    }
    coinPivot.position.y = -0.64 + Math.sin(t + 1.1) * 0.024 + liftY;
    coinPivot.rotation.y = Math.sin(delta) * 0.16;

    built.animate(t, d20Pivot.quaternion, d6Pivot.quaternion);
  };

  applyFrame(phase);

  let activeUntilMs = performance.now() + 600;
  let orbitDragging = false;
  const bumpActive = (ms = 550): void => {
    activeUntilMs = Math.max(activeUntilMs, performance.now() + ms);
    sharedWebGLStudio.wake();
  };
  const onControlsStart = (): void => {
    orbitDragging = true;
    bumpActive(600);
  };
  const onControlsEnd = (): void => {
    orbitDragging = false;
    bumpActive(600);
  };
  const onControlsChange = (): void => bumpActive(450);
  controls.addEventListener("start", onControlsStart);
  controls.addEventListener("end", onControlsEnd);
  controls.addEventListener("change", onControlsChange);
  const onCanvasInteract = (): void => bumpActive(600);
  displayCanvas.addEventListener("pointerdown", onCanvasInteract);
  displayCanvas.addEventListener("wheel", onCanvasInteract, { passive: true });

  let compiled = false;
  const initRenderer = sharedWebGLStudio.getRenderer();
  if (initRenderer && typeof initRenderer.compileAsync === "function") {
    void initRenderer.compileAsync(scene, camera).then(
      () => {
        if (disposed) return;
        compiled = true;
        bumpActive(450);
      },
      () => {
        if (disposed) return;
        compiled = true;
        bumpActive(450);
      },
    );
  } else {
    compiled = true;
  }

  const unregisterLive = sharedWebGLStudio.registerLive({
    id: `dice-stage:${spec.id}:${Math.random().toString(36).slice(2)}`,
    isActive: () => {
      if (disposed || !compiled) return false;
      if (typeof document !== "undefined" && document.hidden) return false;
      if (orbitDragging || autoRotate) return true;
      if (Math.abs(coinFlipProgress - coinTargetSide) > 0.0005) return true;
      return performance.now() < activeUntilMs;
    },
    render: (_renderer, _nowMs, dtSec) => {
      if (disposed) return;
      const dt = Math.min(dtSec, 0.05);

      if (autoRotate) {
        phase = (phase + dt * ((Math.PI * 2) / 9.0)) % (Math.PI * 2);
      }

      if (Math.abs(coinFlipProgress - coinTargetSide) > 0.0005) {
        const diff = coinTargetSide - coinFlipProgress;
        coinFlipProgress +=
          Math.sign(diff) * Math.min(Math.abs(diff), dt * 2.2);
      }

      applyFrame(phase);
      controls.update();
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      sharedWebGLStudio.renderAndBlit(
        scene,
        camera,
        displayCanvas,
        curWidth,
        curHeight,
        dpr,
        1.12,
      );
    },
  });

  const onResize = (): void => {
    if (disposed) return;
    curWidth = Math.max(160, container.clientWidth || 320);
    curHeight = Math.max(160, container.clientHeight || height);
    camera.aspect = curWidth / curHeight;
    camera.updateProjectionMatrix();
    bumpActive(250);
  };
  const ro = new ResizeObserver(onResize);
  ro.observe(container);

  return {
    setAutoRotate(enabled: boolean) {
      autoRotate = enabled;
      bumpActive(300);
    },
    setCoinSide(side: "heads" | "tails") {
      coinTargetSide = side === "tails" ? 1 : 0;
      bumpActive(700);
    },
    flipCoin() {
      coinTargetSide = coinTargetSide > 0.5 ? 0 : 1;
      bumpActive(700);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      unregisterLive();
      ro.disconnect();
      controls.removeEventListener("start", onControlsStart);
      controls.removeEventListener("end", onControlsEnd);
      controls.removeEventListener("change", onControlsChange);
      displayCanvas.removeEventListener("pointerdown", onCanvasInteract);
      displayCanvas.removeEventListener("wheel", onCanvasInteract);
      controls.dispose();
      built.dispose();
      sceneTrack.disposeAll();
      if (displayCanvas.parentNode === container) {
        container.removeChild(displayCanvas);
      }
    },
  };
}

/**
 * Build a unified `@spellwake/stage-3d` Subject adapter for a 7-piece cosmetic
 * dice tile (cached still at rest, wakes up with live tilt & shader glints on hover).
 */
export function createCosmeticDiceTileSubject(
  spec: CosmeticDice3DSpec,
): Model3DSubject {
  const built = buildDice3DAssembly(spec, {
    includeD6: true,
    includeCoin: true,
    includePolyhedralSet: true,
    d20Radius: 0.74,
    d6HalfSize: 0.33,
    coinRadius: 0.38,
    includeLights: true,
  });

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

/**
 * Render an actual 3D studio snapshot of the dice set (all 7 pieces, no
 * plinth) using the single shared WebGL studio so gallery tiles show the
 * real 3D models without allocating per-tile WebGL contexts.
 */
export function renderCosmeticDiceTile3D(
  spec: CosmeticDice3DSpec,
  width = 240,
  height = 240,
): string | null {
  try {
    const env = sharedWebGLStudio.getEnvironment("dice");
    const vp = sharedWebGLStudio.prepareViewport(width, height);
    if (!vp) return null;
    const { renderer } = vp;
    renderer.toneMappingExposure = 1.15;

    const scene = new THREE.Scene();
    if (env) scene.environment = env;

    const camera = new THREE.PerspectiveCamera(34, width / height, 0.1, 50);
    camera.position.set(0, 1.35, 6.75);
    camera.lookAt(0, -0.14, 0);

    const keyLight = new THREE.DirectionalLight(0xfff1dc, 2.1);
    keyLight.position.set(4.5, 6.0, 5.2);
    scene.add(keyLight);

    const rimLight = new THREE.DirectionalLight(0x8ec4ff, 1.4);
    rimLight.position.set(-5.0, 3.6, -4.5);
    scene.add(rimLight);

    const underLight = new THREE.DirectionalLight(0xd4b36a, 0.45);
    underLight.position.set(0, -4.5, 2.5);
    scene.add(underLight);

    const built = buildDice3DAssembly(spec, {
      includeD6: true,
      includeCoin: true,
      includePolyhedralSet: true,
      d20Radius: 0.74,
      d6HalfSize: 0.33,
      coinRadius: 0.38,
      includeLights: true,
    });
    try {
      const d20Pivot = new THREE.Group();
      d20Pivot.position.set(0, 0.28, -0.16);
      d20Pivot.quaternion.copy(built.heroD20Quat);
      d20Pivot.add(built.d20);
      scene.add(d20Pivot);

      const d12Pivot = new THREE.Group();
      d12Pivot.position.set(-1.26, 0.24, -0.36);
      d12Pivot.rotation.set(0.34, 0.48, -0.14);
      if (built.d12) d12Pivot.add(built.d12);
      scene.add(d12Pivot);

      const d10Pivot = new THREE.Group();
      d10Pivot.position.set(1.24, 0.22, -0.36);
      d10Pivot.rotation.set(0.28, -0.42, 0.16);
      if (built.d10) d10Pivot.add(built.d10);
      scene.add(d10Pivot);

      const d8Pivot = new THREE.Group();
      d8Pivot.position.set(-1.18, -0.44, 0.44);
      d8Pivot.rotation.set(0.32, 0.62, -0.2);
      if (built.d8) d8Pivot.add(built.d8);
      scene.add(d8Pivot);

      const d6Pivot = new THREE.Group();
      d6Pivot.position.set(1.16, -0.42, 0.44);
      d6Pivot.rotation.set(0.42, -0.55, 0.18);
      if (built.d6) d6Pivot.add(built.d6);
      scene.add(d6Pivot);

      const d4Pivot = new THREE.Group();
      d4Pivot.position.set(-0.44, -0.64, 0.98);
      d4Pivot.rotation.set(0.22, 0.38, -0.12);
      if (built.d4) d4Pivot.add(built.d4);
      scene.add(d4Pivot);

      const coinPivot = new THREE.Group();
      coinPivot.position.set(0.48, -0.64, 0.94);
      if (built.coin) {
        built.coin.rotation.set(1.22, -0.22, 0.05);
        coinPivot.add(built.coin);
      }
      scene.add(coinPivot);

      built.animate((18 / 90) * Math.PI * 2, d20Pivot.quaternion, d6Pivot.quaternion);
      renderer.render(scene, camera);
      return sharedWebGLStudio.captureRegionDataUrl(
        vp.pixelW,
        vp.pixelH,
        vp.srcY,
        "image/png",
      );
    } finally {
      built.dispose();
    }
  } catch {
    return null;
  }
}

// =============================================================================
// 10. FAST ZERO-WEBGL 2D TILE PAINTER FOR COSMETICS GALLERY CARDS
// =============================================================================

/**
 * Lightweight 2D canvas painter for gallery tiles (no WebGL context per tile).
 * Draws a faceted icosahedral d20 silhouette with each set's authentic material
 * palette, glow aura, and 20-face emblem, plus a mini coin accent.
 */
export function paintCosmeticDice2D(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  spec: CosmeticDice3DSpec,
): void {
  const { body, highlight, shadow, ink, accent } = spec.tilePalette;
  const cx = width * 0.5;
  const cy = height * 0.48;
  const R = Math.min(width, height) * 0.38;

  ctx.clearRect(0, 0, width, height);

  // Subtle ambient glow halo matching the set's plinth glow
  const glow = ctx.createRadialGradient(cx, cy, R * 0.15, cx, cy, R * 1.45);
  glow.addColorStop(0, `${spec.glowHex}55`);
  glow.addColorStop(0.55, `${spec.glowHex}1c`);
  glow.addColorStop(1, "rgba(0,0,0,0)");
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, width, height);

  // Outer hexagonal silhouette of a d20 viewed head-on
  const outer: [number, number][] = [];
  for (let i = 0; i < 6; i++) {
    const a = -Math.PI / 2 + (i * Math.PI) / 3;
    outer.push([cx + Math.cos(a) * R, cy + Math.sin(a) * R]);
  }
  // Central upright equilateral triangle face (the 20 face)
  const innerR = R * 0.58;
  const tri: [number, number][] = [
    [cx, cy - innerR],
    [cx + innerR * Math.sin(Math.PI / 3), cy + innerR * 0.5],
    [cx - innerR * Math.sin(Math.PI / 3), cy + innerR * 0.5],
  ];

  // Fill outer d20 body with directional lighting gradient
  const bodyGrad = ctx.createLinearGradient(cx - R, cy - R, cx + R, cy + R);
  bodyGrad.addColorStop(0, highlight);
  bodyGrad.addColorStop(0.48, body);
  bodyGrad.addColorStop(1, shadow);

  ctx.save();
  ctx.beginPath();
  outer.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
  ctx.closePath();
  ctx.fillStyle = bodyGrad;
  ctx.fill();

  // Subtle facet shading on side triangles
  const facetPairs: [number, number, number, string][] = [
    [0, 1, 0, "rgba(255,255,255,0.16)"],
    [1, 2, 1, "rgba(0,0,0,0.14)"],
    [2, 3, 1, "rgba(0,0,0,0.28)"],
    [3, 4, 2, "rgba(0,0,0,0.22)"],
    [4, 5, 2, "rgba(255,255,255,0.06)"],
    [5, 0, 0, "rgba(255,255,255,0.22)"],
  ];
  for (const [oA, oB, tIdx, fill] of facetPairs) {
    ctx.beginPath();
    ctx.moveTo(outer[oA]![0], outer[oA]![1]);
    ctx.lineTo(outer[oB]![0], outer[oB]![1]);
    ctx.lineTo(tri[tIdx]![0], tri[tIdx]![1]);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
  }

  // Hollow cage or glowing core center treatment
  if (
    spec.archetype === "filigree-cage" ||
    spec.archetype === "astrolabe-cage" ||
    spec.archetype === "living-flame" ||
    spec.archetype === "liquid-core"
  ) {
    const coreGrad = ctx.createRadialGradient(cx, cy + R * 0.04, 2, cx, cy + R * 0.04, innerR * 0.82);
    coreGrad.addColorStop(0, accent);
    coreGrad.addColorStop(0.55, `${spec.glowHex}99`);
    coreGrad.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = coreGrad;
    ctx.beginPath();
    ctx.arc(cx, cy + R * 0.04, innerR * 0.78, 0, Math.PI * 2);
    ctx.fill();
  }

  // Crisp beveled facet wireframe ridges
  const isCage =
    spec.archetype === "filigree-cage" || spec.archetype === "astrolabe-cage";
  ctx.strokeStyle = isCage ? highlight : `${ink}55`;
  ctx.lineWidth = isCage ? 2.4 : 1.15;
  ctx.lineJoin = "round";
  ctx.beginPath();
  outer.forEach(([x, y], i) => (i === 0 ? ctx.moveTo(x, y) : ctx.lineTo(x, y)));
  ctx.closePath();
  ctx.stroke();

  // Connect outer vertices to inner triangle
  const spokes: [number, number][] = [
    [0, 0],
    [1, 0],
    [1, 1],
    [2, 1],
    [3, 1],
    [3, 2],
    [4, 2],
    [5, 2],
    [5, 0],
  ];
  ctx.beginPath();
  for (const [oIdx, tIdx] of spokes) {
    ctx.moveTo(outer[oIdx]![0], outer[oIdx]![1]);
    ctx.lineTo(tri[tIdx]![0], tri[tIdx]![1]);
  }
  ctx.moveTo(tri[0]![0], tri[0]![1]);
  ctx.lineTo(tri[1]![0], tri[1]![1]);
  ctx.lineTo(tri[2]![0], tri[2]![1]);
  ctx.closePath();
  ctx.stroke();

  // Draw crisp 20 numeral on the central face
  ctx.font = `700 ${Math.round(R * 0.44)}px Georgia, "Palatino Linotype", serif`;
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillStyle = "rgba(0,0,0,0.45)";
  ctx.fillText("20", cx + 1, cy + R * 0.08 + 1);
  ctx.fillStyle = ink;
  ctx.fillText("20", cx, cy + R * 0.08);
  ctx.restore();

  // Mini matching d2 coin badge at bottom-right
  const coinR = R * 0.28;
  const coinX = cx + R * 0.78;
  const coinY = cy + R * 0.68;
  ctx.save();
  ctx.beginPath();
  ctx.arc(coinX, coinY, coinR, 0, Math.PI * 2);
  ctx.fillStyle = spec.coin.faceColor;
  ctx.fill();
  ctx.strokeStyle = spec.coin.collarColor;
  ctx.lineWidth = 2.2;
  ctx.stroke();
  drawSpellwakeLogoVector(ctx, coinX, coinY, coinR / 44, spec.coin.emblemColor);
  ctx.restore();
}
