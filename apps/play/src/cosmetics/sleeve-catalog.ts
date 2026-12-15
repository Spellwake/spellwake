import type { CosmeticSleeve3DSpec } from "@spellwake/game-scene";
import { MAGIC_CARD_BACK_ID } from "./card-backs";
import type { ShopItem } from "./cosmetic-sources";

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
 * Original store IDs follow the order in the 20261206000500 seed.
 * - 4 Free Default Sleeves (Spellwake Midnight Matte/Gloss, Obsidian Charcoal Matte/Gloss)
 * - 2 Free Default Card Backs (Spellwake Midnight Back, Classic Magic Back)
 * - 1 Promoted Store Card Back ($1.99 Spellwake Gilded Obsidian Back, 2K-baked PBR + fxMode 7)
 * - 24 Classic Solid Color Sleeves ($0.49 each: 12 colors x Matte & Gloss)
 * - 6 Specialty Store Sleeves ($1.49 to $3.49: 5 upgraded PBR sleeves + Clear Rigid Toploader)
 * - 6 Premium Collector Store Sleeves ($3.99 to $4.99: museum-grade sculpted PBR + live shaders)
 *
 * The 10 Patreon Exclusive sleeves and card backs live in `PATREON_SLEEVE_AND_BACK_SPECS`
 * below so they resolve cleanly via `resolveSleeve3DSpec` without appearing as paid store items.
 */
const ORIGINAL_SLEEVE_AND_BACK_SPECS: readonly CosmeticSleeve3DSpec[] = [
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

  // ---- 6 SPECIALTY STORE SLEEVES ($1.49 - $3.49) ----
  {
    id: "store-sleeve-blood-ruby-mirror-gloss",
    name: "Blood Ruby Mirror Gloss",
    category: "Store Sleeve",
    price: "$1.49",
    finishKind: "premium-pbr",
    premiumSlug: "ruby_mirror_gloss",
    notes:
      "Deep faceted liquid pigeon-blood ruby lacquer with wet mirror clearcoat, internal gemstone fire, and rose hairline glints.",
  },
  {
    id: "store-sleeve-emerald-dual-matte",
    name: "Emerald Shadow Dual Matte",
    category: "Store Sleeve",
    price: "$1.99",
    finishKind: "premium-pbr",
    premiumSlug: "emerald_dual_matte",
    notes:
      "Forest-emerald pebbled matte outer shell with debossed botanical relief, velvet sheen, and a pitch-black Dual Matte inner liner.",
  },
  {
    id: "store-sleeve-brushed-gunmetal-brass",
    name: "Brushed Gunmetal & Brass",
    category: "Store Sleeve",
    price: "$2.49",
    finishKind: "premium-pbr",
    premiumSlug: "gunmetal_brass",
    notes:
      "Horizontally brushed anodized gunmetal alloy with anisotropic shimmer and sparkling burnished brass frame and corner rivets.",
  },
  {
    id: "store-sleeve-prismatic-holo-film",
    name: "Prismatic Holo Film",
    category: "Store Sleeve",
    price: "$2.99",
    finishKind: "premium-pbr",
    premiumSlug: "prismatic_holo",
    notes:
      "Symmetrical silver-etched astrolabe on dark obsidian with live Airy rainbow diffraction and silver micro-glints.",
  },
  {
    id: "store-sleeve-gilded-foil-stamped",
    name: "Gilded Foil-Stamped Obsidian",
    category: "Store Sleeve",
    price: "$3.49",
    finishKind: "premium-pbr",
    premiumSlug: "gilded_foil_obsidian",
    notes:
      "Velvet-obsidian pebbled matte sleeve hot-stamped with sparkling 24k gold sanctuary arch and celestial compass rose.",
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

  // ---- 6 PREMIUM COLLECTOR STORE SLEEVES ($3.99 - $4.99) ----
  {
    id: "store-sleeve-celestial-astrolabe",
    name: "Celestial Astrolabe",
    category: "Store Sleeve",
    price: "$3.99",
    finishKind: "premium-pbr",
    premiumSlug: "celestial_astrolabe",
    notes:
      "Velvet midnight-obsidian matte collector sleeve hot-stamped with a 24k gold celestial astrolabe and live metallic micro-glints.",
  },
  {
    id: "store-sleeve-blood-ruby-lacquer",
    name: "Blood Ruby Art-Deco Lacquer",
    category: "Store Sleeve",
    price: "$3.99",
    finishKind: "premium-pbr",
    premiumSlug: "blood_ruby_lacquer",
    notes:
      "Faceted pigeon-blood ruby piano-lacquer collector sleeve with wet mirror clearcoat, internal gemstone fire, and Art-Deco rose-gold filigree.",
  },
  {
    id: "store-sleeve-obsidian-kintsugi",
    name: "Obsidian Kintsugi",
    category: "Store Sleeve",
    price: "$4.49",
    finishKind: "premium-pbr",
    premiumSlug: "obsidian_kintsugi",
    notes:
      "Matte volcanic basalt ceramic collector sleeve fractured with molten 24k gold kintsugi seams and satin lacquer glaze.",
  },
  {
    id: "store-sleeve-cathedral-stained",
    name: "Prism Mosaic",
    category: "Store Sleeve",
    price: "$4.49",
    finishKind: "premium-pbr",
    premiumSlug: "prism_mosaic",
    notes:
      "A wheel of rainbow glass set in two fine rings of lead.",
  },
  {
    id: "store-sleeve-verdant-sanctuary",
    name: "Verdant Sanctuary",
    category: "Store Sleeve",
    price: "$3.99",
    finishKind: "premium-pbr",
    premiumSlug: "verdant_sanctuary",
    notes:
      "Forest-emerald pebbled matte botanical sanctuary collector sleeve accented with burnished bronze filigree and velvet sheen.",
  },
  {
    id: "store-sleeve-opaline-nacre",
    name: "Opaline Mother-of-Pearl",
    category: "Store Sleeve",
    price: "$4.99",
    finishKind: "premium-pbr",
    premiumSlug: "opaline_nacre",
    notes:
      "Iridescent mother-of-pearl nacre inlay collector sleeve framed in brushed platinum with live shifting pearlescent diffraction.",
  },
];

/** These UUIDs are stable across display order changes. */
const PRINTED_BACKS = [
  {
    uuid: "e0000008-0001-4000-8000-000000000001",
    slug: "locksmith",
    name: "Locksmith",
    price: "$1.49",
    notes: "Opposing trefoil keys turn around a red escutcheon.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000002",
    slug: "the-bellows",
    name: "The Bellows",
    price: "$1.49",
    notes: "Alternating folds of scarlet and apricot meet at a bone pin.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000003",
    slug: "folded-peaks",
    name: "Folded Peaks",
    price: "$1.49",
    notes: "A ribbon of pale sky separates two angular mountain ranges.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000004",
    slug: "porcelain-garden",
    name: "Porcelain Garden",
    price: "$1.99",
    notes: "Cobalt vines curl around three ceramic rosettes.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000005",
    slug: "the-rookery",
    name: "The Rookery",
    price: "$1.99",
    notes: "Twin stairways cross under a vermilion sky.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000006",
    slug: "two-harbors",
    name: "Two Harbors",
    price: "$1.99",
    notes: "A beam sweeps across the headland to the opposite shore.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000007",
    slug: "briar-hare",
    name: "Briar Hare",
    price: "$1.99",
    notes: "Two running hares cross a hedge of rose hips.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000008",
    slug: "moon-gate",
    name: "Moon Gate",
    price: "$2.49",
    notes: "A crescent hangs between pines above the arch of a bridge.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000009",
    slug: "deep-sound",
    name: "Deep Sound",
    price: "$2.49",
    notes: "Coral squid trail looping tentacles across a midnight sea.",
  },
  {
    uuid: "e0000008-0001-4000-8000-000000000010",
    slug: "night-orchard",
    name: "Night Orchard",
    price: "$2.49",
    notes: "Split pomegranates set between mirrored olive branches.",
  },
] as const;

export const LOCKED_SLEEVE_AND_BACK_SPECS: readonly CosmeticSleeve3DSpec[] = [
  ...ORIGINAL_SLEEVE_AND_BACK_SPECS,
  {
    id: "store-sleeve-cathedral-rose",
    name: "Cathedral Stained Glass",
    category: "Store Sleeve",
    price: "$4.49",
    finishKind: "premium-pbr",
    premiumSlug: "cathedral_stained",
    notes: "A gilded rose window framed by five arches of jewel-toned glass.",
  },
  ...PRINTED_BACKS.map(({ slug, name, price, notes }): CosmeticSleeve3DSpec => ({
    id: `store-back-${slug}`,
    name,
    price,
    notes,
    category: "Store Card Back",
    finishKind: "bare-card",
    defaultBackStyle: slug,
  })),
];

/**
 * 10 Patreon Exclusive sleeves and card backs (5 tiers x sleeve + card back).
 * Unlocked via `app.tier_cosmetic` — never listed for cash purchase in the store.
 */
export const PATREON_SLEEVE_AND_BACK_SPECS: readonly CosmeticSleeve3DSpec[] = [
  {
    id: "patreon-01-initiate-sleeve",
    name: "Initiate Compass Matte Sleeve",
    category: "Patreon Sleeve",
    price: "Patreon Tier I",
    finishKind: "patreon-print",
    patreonTier: "patreon-01-initiate",
    notes:
      "Dusk-indigo micro-pebbled matte sleeve with parchment interior lip and debossed compass crest (Patreon Tier I).",
  },
  {
    id: "patreon-01-initiate-back",
    name: "Initiate Grimoire Card Back",
    category: "Patreon Card Back",
    price: "Patreon Tier I",
    finishKind: "bare-card",
    patreonTier: "patreon-01-initiate",
    defaultBackStyle: "patreon-01-initiate",
    notes:
      "Blind-tooled dusk leatherette card back with brass astrolabe rules and glowing amber spark (Patreon Tier I).",
  },
  {
    id: "patreon-02-adept-sleeve",
    name: "Adept Moonlit Rune Sleeve",
    category: "Patreon Sleeve",
    price: "Patreon Tier II",
    finishKind: "patreon-print",
    patreonTier: "patreon-02-adept",
    notes:
      "Twilight-teal dual-matte sleeve with brushed-silver collar and etched silver rune circles (Patreon Tier II).",
  },
  {
    id: "patreon-02-adept-back",
    name: "Adept Moonstone Grimoire Back",
    category: "Patreon Card Back",
    price: "Patreon Tier II",
    finishKind: "bare-card",
    patreonTier: "patreon-02-adept",
    defaultBackStyle: "patreon-02-adept",
    notes:
      "Silver-edged rune-grimoire card back with lunation arcs and adularescent Moonstone cabochon (Patreon Tier II).",
  },
  {
    id: "patreon-03-mage-sleeve",
    name: "Mage Stormglass Foil Sleeve",
    category: "Patreon Sleeve",
    price: "Patreon Tier III",
    finishKind: "patreon-print",
    patreonTier: "patreon-03-mage",
    notes:
      "Midnight-cobalt satin-gloss sleeve with selective antique-brass and cyan-violet lightning foil (Patreon Tier III).",
  },
  {
    id: "patreon-03-mage-back",
    name: "Mage Arcane Tome Card Back",
    category: "Patreon Card Back",
    price: "Patreon Tier III",
    finishKind: "bare-card",
    patreonTier: "patreon-03-mage",
    defaultBackStyle: "patreon-03-mage",
    notes:
      "Indigo-obsidian bookbinding card back with inlaid brass clasps and stormglass diffraction oval (Patreon Tier III).",
  },
  {
    id: "patreon-04-archmage-sleeve",
    name: "Archmage Astral Astrolabe Sleeve",
    category: "Patreon Sleeve",
    price: "Patreon Tier IV",
    finishKind: "patreon-print",
    patreonTier: "patreon-04-archmage",
    notes:
      "Obsidian-amethyst velvet-matte sleeve with prismatic foil-stamped planetary orbits and star glints (Patreon Tier IV).",
  },
  {
    id: "patreon-04-archmage-back",
    name: "Archmage Astral Vault Card Back",
    category: "Patreon Card Back",
    price: "Patreon Tier IV",
    finishKind: "bare-card",
    patreonTier: "patreon-04-archmage",
    defaultBackStyle: "patreon-04-archmage",
    notes:
      "Royal obsidian-amethyst card back with brushed platinum frame and iridescent 8-point star compass (Patreon Tier IV).",
  },
  {
    id: "patreon-05-benefactor-sleeve",
    name: "Benefactor Eternal Forge Sleeve",
    category: "Patreon Sleeve",
    price: "Patreon Tier V",
    finishKind: "patreon-print",
    patreonTier: "patreon-05-benefactor",
    notes:
      "Crushed burgundy-obsidian velvet sleeve with embossed 24k gold sovereign crown and sunburst (Patreon Tier V).",
  },
  {
    id: "patreon-05-benefactor-back",
    name: "Benefactor Royal Heirloom Back",
    category: "Patreon Card Back",
    price: "Patreon Tier V",
    finishKind: "bare-card",
    patreonTier: "patreon-05-benefactor",
    defaultBackStyle: "patreon-05-benefactor",
    notes:
      "Gilt-beveled heirloom card back with twin sovereign crowns, ruby corner studs, and ruby diamond (Patreon Tier V).",
  },
];

const ALL_RESOLVABLE_SLEEVE_AND_BACK_SPECS: readonly CosmeticSleeve3DSpec[] = [
  ...LOCKED_SLEEVE_AND_BACK_SPECS,
  ...PATREON_SLEEVE_AND_BACK_SPECS,
];

const SPEC_BY_ID = new Map<string, CosmeticSleeve3DSpec>(
  ALL_RESOLVABLE_SLEEVE_AND_BACK_SPECS.map((spec) => [spec.id, spec]),
);

/** Original IDs 38 to 48 are dice. Printed backs use a separate namespace. */
export const STORE_SLEEVE_AND_BACK_CANONICAL_IDS: Readonly<
  Record<string, string>
> = Object.fromEntries([
  ...ORIGINAL_SLEEVE_AND_BACK_SPECS.filter((spec) => spec.price !== "Free").map(
    (spec, index) => [
      spec.id,
      `e0000005-0001-4000-8000-${String(index + 1).padStart(12, "0")}`,
    ],
  ),
  ["store-sleeve-cathedral-rose", "e0000005-0001-4000-8000-000000000051"],
  ...PRINTED_BACKS.map(({ slug, uuid }) => [`store-back-${slug}`, uuid]),
]);

const LEGACY_ID_ALIASES: Readonly<Record<string, string>> = {
  "00000000-0000-4000-8000-000000000001": "preview-back-classic",
  "store-sleeve-blood-red-orig-gloss": "store-solid-blood-red-gloss",
  "00000000-0000-4000-8000-000000000002": "preview-sleeve-classic",
  "00000000-0000-4000-8000-000000000012": "default-sleeve-midnight-gloss",
  "00000000-0000-4000-8000-000000000013": "default-sleeve-midnight-solid-matte",
  "00000000-0000-4000-8000-000000000014": "default-sleeve-charcoal-gloss",
  // Canonical Paid Store Sleeve & Card Back DB UUIDs
  ...Object.fromEntries(
    Object.entries(STORE_SLEEVE_AND_BACK_CANONICAL_IDS).map(([specId, uuid]) => [
      uuid,
      specId,
    ]),
  ),
  // Canonical Patreon Sleeve & Card Back DB UUIDs
  "e0000006-0001-4000-8000-000000000001": "patreon-01-initiate-sleeve",
  "e0000006-0001-4000-8000-000000000002": "patreon-01-initiate-back",
  "e0000006-0001-4000-8000-000000000005": "patreon-02-adept-sleeve",
  "e0000006-0001-4000-8000-000000000006": "patreon-02-adept-back",
  "e0000006-0001-4000-8000-000000000009": "patreon-03-mage-sleeve",
  "e0000006-0001-4000-8000-000000000010": "patreon-03-mage-back",
  "e0000006-0001-4000-8000-000000000013": "patreon-04-archmage-sleeve",
  "e0000006-0001-4000-8000-000000000014": "patreon-04-archmage-back",
  "e0000006-0001-4000-8000-000000000017": "patreon-05-benefactor-sleeve",
  "e0000006-0001-4000-8000-000000000018": "patreon-05-benefactor-back",
  [MAGIC_CARD_BACK_ID]: "preview-back-magic",
};

/** Resolve any canonical ID, legacy alias, or backend assetRef to a locked 3D sleeve/back spec. */
export function resolveSleeve3DSpec(
  idOrAssetRef: string | null | undefined,
): CosmeticSleeve3DSpec | null {
  if (!idOrAssetRef) return null;
  const trimmed = idOrAssetRef.trim();
  if (!trimmed) return null;
  const key = trimmed.toLowerCase();
  return SPEC_BY_ID.get(LEGACY_ID_ALIASES[key] ?? key) ?? null;
}

/** Resolve the visible reverse. An opaque sleeve covers the back. A clear holder exposes it. */
export function resolveDeckSleeve(deck: {
  sleeveId: string | null;
  backId: string | null;
}): CosmeticSleeve3DSpec | null {
  if (deck.sleeveId !== null) {
    const sleeve = resolveSleeve3DSpec(deck.sleeveId);
    if (!sleeve || sleeve.finishKind === "bare-card") return null;
    if (sleeve.finishKind !== "clear-rigid-toploader") return sleeve;
  }
  const back = resolveSleeve3DSpec(deck.backId);
  return back?.finishKind === "bare-card" ? back : null;
}

/** Shop catalog items generated directly from the locked 3D sleeve and card back specs. */
export const LOCKED_SLEEVE_AND_BACK_SHOP_ITEMS: readonly ShopItem[] =
  LOCKED_SLEEVE_AND_BACK_SPECS.map((spec): ShopItem => {
    const isBack = spec.finishKind === "bare-card";
    const isFree = spec.price === "Free";
    const isPatreon =
      spec.category === "Patreon Sleeve" ||
      spec.category === "Patreon Card Back";
    return {
      id: spec.id,
      name: spec.name,
      kind: isBack ? "back" : "sleeve",
      subtitle: spec.notes,
      badge: isFree
        ? "Free Default"
        : isPatreon
          ? spec.price
          : spec.category === "Classic Color Sleeve"
            ? "Classic Colors"
            : "Store",
      look: { sleeve3d: { id: spec.id } },
      isOwned: isFree,
      isSold: !isFree && !isPatreon,
      price: isFree || isPatreon ? null : spec.price,
    };
  });
