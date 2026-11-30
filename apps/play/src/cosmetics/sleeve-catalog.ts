import type { CosmeticSleeve3DSpec } from "@spellwake/game-scene";
import { MAGIC_CARD_BACK_ID } from "./card-backs";
import type { ShopItem } from "./cosmetic-sources";

const BASE = import.meta.env.BASE_URL;

export type ClassicSolidSleeveColor = {
  slug: string;
  name: string;
  hex: number;
  css: string;
};

/** 12 locked classic solid tournament sleeve colors, each offered in Matte and Gloss at $0.49. */
export const CLASSIC_SOLID_SLEEVE_COLORS: readonly ClassicSolidSleeveColor[] = [
  { slug: "blood-red", name: "Blood Red", hex: 0x88101c, css: "#88101c" },
  { slug: "royal-sapphire", name: "Royal Sapphire", hex: 0x16377a, css: "#16377a" },
  { slug: "forest-emerald", name: "Forest Emerald", hex: 0x165134, css: "#165134" },
  { slug: "ivory-pearl", name: "Ivory Pearl", hex: 0xd8d0be, css: "#d8d0be" },
  { slug: "imperial-gold", name: "Imperial Gold", hex: 0xb8882c, css: "#b8882c" },
  { slug: "amethyst-violet", name: "Amethyst Violet", hex: 0x4b236b, css: "#4b236b" },
  { slug: "burnt-ember", name: "Burnt Ember", hex: 0xb54516, css: "#b54516" },
  { slug: "teal-abyss", name: "Teal Abyss", hex: 0x10555c, css: "#10555c" },
  { slug: "rose-quartz", name: "Rose Quartz", hex: 0xa83264, css: "#a83264" },
  { slug: "slate-steel", name: "Slate Steel", hex: 0x485260, css: "#485260" },
  { slug: "deep-burgundy", name: "Deep Burgundy", hex: 0x571326, css: "#571326" },
  { slug: "sage-moss", name: "Sage Moss", hex: 0x455f42, css: "#455f42" },
];

export const CLASSIC_SOLID_SPECS: readonly CosmeticSleeve3DSpec[] =
  CLASSIC_SOLID_SLEEVE_COLORS.flatMap((color) => [
    {
      id: `store-solid-${color.slug}-matte`,
      name: `${color.name} Matte`,
      category: "Classic Color Sleeve" as const,
      price: "$0.49",
      finishKind: "solid-color-matte" as const,
      solidHex: color.hex,
      notes: `Classic ${color.name} tournament pebbled matte sleeve with pinched heat-welded seams ($0.49).`,
    },
    {
      id: `store-solid-${color.slug}-gloss`,
      name: `${color.name} Gloss`,
      category: "Classic Color Sleeve" as const,
      price: "$0.49",
      finishKind: "solid-color-gloss" as const,
      solidHex: color.hex,
      notes: `Classic ${color.name} tournament smooth high-gloss sleeve with pinched heat-welded seams ($0.49).`,
    },
  ]);

/**
 * Canonical 37-item locked 3D sleeve and card back catalog:
 * - 4 Free Default Sleeves (Spellwake Midnight Matte/Gloss, Obsidian Charcoal Matte/Gloss)
 * - 2 Free Default Card Backs (Spellwake Midnight Back, Classic Magic Back)
 * - 1 Promoted Store Card Back ($1.99 Spellwake Gilded Obsidian Back)
 * - 24 Classic Solid Color Sleeves ($0.49 each: 12 colors x Matte & Gloss)
 * - 6 Premium Specialty Store Sleeves ($1.49 to $3.49)
 */
export const LOCKED_SLEEVE_AND_BACK_SPECS: readonly CosmeticSleeve3DSpec[] = [
  // ---- 4 FREE DEFAULT SLEEVES + 2 FREE DEFAULT CARD BACKS ----
  {
    id: "preview-sleeve-classic",
    name: "Spellwake Midnight Matte",
    category: "Free Default",
    price: "Free",
    finishKind: "midnight-default-matte",
    notes:
      "Clean midnight-navy pebbled matte sleeve with the official Spellwake emblem and pinched heat-welded edges.",
  },
  {
    id: "default-sleeve-midnight-gloss",
    name: "Spellwake Midnight Gloss",
    category: "Free Default",
    price: "Free",
    finishKind: "midnight-default-gloss",
    notes:
      "Smooth high-gloss clearcoat version of the Spellwake Midnight sleeve with the official Spellwake emblem and pinched welded edges.",
  },
  {
    id: "default-sleeve-midnight-solid-matte",
    name: "Obsidian Charcoal Matte",
    category: "Free Default",
    price: "Free",
    finishKind: "charcoal-default-matte",
    notes:
      "Solid obsidian-charcoal everyday tournament matte sleeve with fine pebbled micro-grain and pinched welded edges.",
  },
  {
    id: "default-sleeve-charcoal-gloss",
    name: "Obsidian Charcoal Gloss",
    category: "Free Default",
    price: "Free",
    finishKind: "charcoal-default-gloss",
    notes:
      "Smooth high-gloss clearcoat solid obsidian-charcoal everyday tournament sleeve with pinched welded edges.",
  },
  {
    id: "preview-back-classic",
    name: "Spellwake Midnight Back",
    category: "Free Default Back",
    price: "Free",
    finishKind: "bare-card",
    defaultBackStyle: "spellwake-midnight-default",
    notes:
      "Flat smooth cardstock back using the official Spellwake intertwined flame emblem and matching midnight-navy palette.",
  },
  {
    id: "preview-back-magic",
    name: "Classic Magic Back",
    category: "Free Default Back",
    price: "Free",
    finishKind: "bare-card",
    defaultBackStyle: "classic-magic",
    notes: "Timeless flat tabletop cardstock back styled for authentic paper familiarity.",
  },

  // ---- PROMOTED STORE CARD BACK ----
  {
    id: "store-back-spellwake-gilded-obsidian",
    name: "Spellwake Gilded Obsidian Back",
    category: "Store Card Back",
    price: "$1.99",
    finishKind: "bare-card",
    defaultBackStyle: "spellwake-gilded-store",
    notes:
      "Flat obsidian cardstock back with the official Spellwake emblem and chamfered double 24k gold frame that dynamically sparkles in 3D.",
  },

  // ---- 24 CLASSIC SOLID COLOR SLEEVES ($0.49 EACH) ----
  ...CLASSIC_SOLID_SPECS,

  // ---- 6 PREMIUM SPECIALTY STORE SLEEVES ($1.49 - $3.49) ----
  {
    id: "store-sleeve-blood-ruby-mirror-gloss",
    name: "Blood Ruby Mirror Gloss",
    category: "Store Sleeve",
    price: "$1.49",
    finishKind: "ruby-mirror-gloss",
    notes:
      "Deep faceted liquid pigeon-blood ruby lacquer with wet mirror clearcoat and chamfered ruby-rose hairline borders.",
  },
  {
    id: "store-sleeve-emerald-dual-matte",
    name: "Emerald Shadow Dual Matte",
    category: "Store Sleeve",
    price: "$1.99",
    finishKind: "emerald-dual-matte",
    textureUrl: `${BASE}cosmetics/store/sleeves/emerald-dual-matte/texture.jpg`,
    notes:
      "Forest-emerald pebbled matte outer shell with debossed botanical corners and a pitch-black Dual Matte inner liner.",
  },
  {
    id: "store-sleeve-brushed-gunmetal-brass",
    name: "Brushed Gunmetal & Brass",
    category: "Store Sleeve",
    price: "$2.49",
    finishKind: "gunmetal-brass",
    textureUrl: `${BASE}cosmetics/store/sleeves/brushed-gunmetal-brass/texture.jpg`,
    notes:
      "Horizontally brushed anodized gunmetal alloy with live sparkling burnished brass double frame, corner rivets, and central diamond emblem.",
  },
  {
    id: "store-sleeve-prismatic-holo-film",
    name: "Prismatic Holo Film",
    category: "Store Sleeve",
    price: "$2.99",
    finishKind: "prismatic-holo",
    notes:
      "Symmetrical silver-etched astrolabe on dark obsidian with live 3D light-angle prismatic rainbow diffraction.",
  },
  {
    id: "store-sleeve-gilded-foil-stamped",
    name: "Gilded Foil-Stamped Obsidian",
    category: "Store Sleeve",
    price: "$3.49",
    finishKind: "gilded-foil-obsidian",
    textureUrl: `${BASE}cosmetics/store/sleeves/gilded-foil-stamped/texture.jpg`,
    notes:
      "Velvet-obsidian pebbled matte sleeve hot-stamped with dynamic sparkling 24k gold sanctuary arch and celestial compass rose.",
  },
  {
    id: "store-sleeve-clear-rigid-toploader",
    name: "Clear Rigid Toploader",
    category: "Store Sleeve",
    price: "$3.49",
    finishKind: "clear-rigid-toploader",
    notes:
      "Seamless beveled crystal-clear polycarbonate rigid 3D toploader with all four outer corners smoothly radiused and an open flat top slot.",
  },
];

const SPEC_BY_ID = new Map<string, CosmeticSleeve3DSpec>(
  LOCKED_SLEEVE_AND_BACK_SPECS.map((spec) => [spec.id, spec]),
);

const LEGACY_ID_ALIASES: Readonly<Record<string, string>> = {
  "store-sleeve-blood-red-orig-gloss": "store-solid-blood-red-gloss",
  [MAGIC_CARD_BACK_ID]: "preview-back-magic",
};

/** Resolve any canonical ID, legacy alias, or backend assetRef to a locked 3D sleeve/back spec. */
export function resolveSleeve3DSpec(
  idOrAssetRef: string | null | undefined,
): CosmeticSleeve3DSpec | null {
  if (!idOrAssetRef) return null;
  const trimmed = idOrAssetRef.trim();
  if (!trimmed) return null;
  const direct = SPEC_BY_ID.get(trimmed);
  if (direct) return direct;
  const aliased = LEGACY_ID_ALIASES[trimmed];
  if (aliased) return SPEC_BY_ID.get(aliased) ?? null;

  const lower = trimmed.toLowerCase();
  for (const spec of LOCKED_SLEEVE_AND_BACK_SPECS) {
    if (lower === spec.id || lower.includes(spec.id)) {
      return spec;
    }
  }
  return null;
}

/** Shop catalog items generated directly from the 37 locked 3D sleeve and card back specs. */
export const LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS: readonly ShopItem[] =
  LOCKED_SLEEVE_AND_BACK_SPECS.map((spec): ShopItem => {
    const isBack = spec.finishKind === "bare-card";
    const isFree = spec.price === "Free";
    return {
      id: spec.id,
      name: spec.name,
      kind: isBack ? "back" : "sleeve",
      subtitle: spec.notes,
      badge: isFree
        ? "Free Default"
        : spec.category === "Classic Color Sleeve"
          ? "Classic Colors"
          : "Store",
      look: { sleeve3d: { id: spec.id } },
      isOwned: isFree,
      isSold: !isFree,
      price: isFree ? null : spec.price,
    };
  });
