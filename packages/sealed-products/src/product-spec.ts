/** Sealed product forms. Preserve the order of model kinds for print-edition IDs. */
import type { PackThickness, PackTier } from "@spellwake/booster-pack";

export const SEALED_PRODUCT_LINES = [
  "draft_booster",
  "play_booster",
  "set_booster",
  "collector_booster",
  "jumpstart_booster",
  "promo_pack",
  "theme_booster",
  "micro_booster",
  "tournament_pack",
  "precon_deck",
  "duel_deck",
  "prerelease_pack",
  "booster_box",
  "bundle",
  "gift_bundle",
  "commander_deck",
  "starter_kit",
  "secret_lair",
  "box_set",
  "anthology_box",
  "multiplayer_box",
  "sealed_case",
] as const;

export type SealedProductLine = (typeof SEALED_PRODUCT_LINES)[number];

export const SEALED_PRODUCT_MODEL_KINDS = [
  "booster_pack",
  "theme_booster",
  "prerelease_pack",
  "booster_box",
  "collector_display_box",
  "bundle_box",
  "commander_precon_box",
  "planeswalker_window_box",
  "starter_kit_box",
  "secret_lair_sleeve",
  "scene_box",
  "spellbook_vault",
  "collector_vault_box",
  "vintage_deck_box",
  "multiplayer_board_box",
  "master_carton",
  "modern_deck_box",
  "draft_multipack",
  "collector_tin",
  "toolkit_box",
  "multi_deck_display",
  "secret_lair_bundle_box",
  "modern_tournament_pack",
] as const;

export type SealedProductModelKind =
  (typeof SEALED_PRODUCT_MODEL_KINDS)[number];

export type SealedSurfaceFinish = "matte" | "satin" | "collector_foil";

export type SealedLegalityScope =
  "tournament_legal" | "casual_un_set" | "memorabilia_gold_border";

export interface SealedProductSkin {
  readonly setCode: string;
  readonly title: string;
  readonly primaryColor: number;
  readonly accentColor: number;
  readonly trimColor: number;
  readonly finish: SealedSurfaceFinish;
  /** Optional official Scryfall set key artwork URL (full-bleed retail wrap). */
  readonly artUrl?: string | null;
  /** Optional secondary Scryfall artwork URL (used for second Starter/Duel Kit window). */
  readonly secondaryArtUrl?: string | null;
  /** Optional full Scryfall Commander card image URL displayed inside the Commander Precon window. */
  readonly commanderCardUrl?: string | null;
  /** Optional list of up to 5 Scryfall card image URLs for Secret Lair Drop cards. */
  readonly revealedCardUrls?: readonly string[];
  readonly dropCardUrls?: readonly (string | null | undefined)[];
  /** Optional official Scryfall SVG set symbol URL. */
  readonly symbolUrl?: string | null;
  /** Optional Pack Architecture v3 tier for booster pouches. */
  readonly packTier?: PackTier;
  /** Optional pillow thickness profile for booster pouches (`slim`, `standard`, `thick`). */
  readonly packThickness?: PackThickness;
  /** Optional pack count for display boxes (4, 12, 18, 24, 30, 36, 45, 60) or cases. */
  readonly packCount?: number;
  /** Optional custom uppercase badge line printed on packaging (e.g. "COLLECTOR BOOSTER DISPLAY"). */
  readonly retailBadgeOverride?: string | null;
  /** Optional custom contents micro-line printed on packaging (e.g. "12 COLLECTOR BOOSTERS · 15 CARDS"). */
  readonly contentsLineOverride?: string | null;
  /** Hide interior booster-pack meshes when a multi-deck box (e.g. Beginner Box) contains only fixed decks/cards. */
  readonly hideInnerBoosterPacks?: boolean;
  /** Equipped/default Spellwake 3D dice cosmetic ID rendered inside openings that include a D20. */
  readonly diceId?: string | null;
  /** Explicit legality scope so memorabilia & Un-sets stay clear of competitive formats. */
  readonly legalityScope?: SealedLegalityScope;
  /** Internal fast-path hint for closed 240px grid stills (skips invisible inner packs & uses compact canvas maps). */
  readonly thumbnailMode?: boolean;
}

export const DEFAULT_PRODUCT_SKIN: SealedProductSkin = {
  setCode: "FDN",
  title: "Foundations",
  primaryColor: 0x162442,
  accentColor: 0xe3b14d,
  trimColor: 0x0b101d,
  finish: "satin",
  artUrl:
    "https://cards.scryfall.io/art_crop/front/7/a/7a69a618-d588-4745-8ede-0ff0a9f356f1.jpg?1783909092",
  secondaryArtUrl:
    "https://cards.scryfall.io/art_crop/front/c/b/cb28d217-795e-4320-a032-cd713f7ecc8a.jpg?1783909073",
  symbolUrl: "https://svgs.scryfall.io/sets/fdn.svg",
  packTier: "play",
  packThickness: "standard",
  packCount: 36,
  legalityScope: "tournament_legal",
};

export function productLineToModelKind(
  line: SealedProductLine,
): SealedProductModelKind {
  switch (line) {
    case "draft_booster":
    case "play_booster":
    case "set_booster":
    case "collector_booster":
    case "jumpstart_booster":
    case "promo_pack":
    case "micro_booster":
      return "booster_pack";
    case "theme_booster":
      return "theme_booster";
    case "tournament_pack":
      return "vintage_deck_box";
    case "precon_deck":
      return "modern_deck_box";
    case "prerelease_pack":
      return "prerelease_pack";
    case "booster_box":
      return "booster_box";
    case "bundle":
    case "gift_bundle":
      return "bundle_box";
    case "box_set":
    case "anthology_box":
      return "collector_vault_box";
    case "commander_deck":
      return "commander_precon_box";
    case "starter_kit":
    case "duel_deck":
      return "starter_kit_box";
    case "secret_lair":
      return "secret_lair_sleeve";
    case "multiplayer_box":
      return "multiplayer_board_box";
    case "sealed_case":
      return "master_carton";
  }
}

/**
 * Resolve the exact physical 3D model kind for a sealed product, refining
 * coarse product lines into dedicated silhouettes (Collector Booster Display,
 * Planeswalker / Intro Pack Window Box, Theme Booster, Scene Box, and
 * From the Vault / Signature Spellbook).
 */
export function resolveSealedModelKind(
  line: SealedProductLine,
  title?: string | null,
  subtype?: string | null,
  releaseYear?: number,
  setCode?: string,
): SealedProductModelKind {
  const n = `${title ?? ""} ${subtype ?? ""}`.toLowerCase();
  // Identify outer packaging before looking at an individual deck or pack.
  if (line === "sealed_case") return "master_carton";
  if (
    line === "secret_lair" ||
    (line !== "commander_deck" && /\bsecret lair\b/.test(n))
  ) {
    if (n.includes("festival in a box")) return "collector_vault_box";
    if (
      /\b(?:bundle|superdrop|(?:drop|secret lair) collection|collection of drops|set of (?:[2-9]|[1-9]\d+))\b/.test(n) ||
      /\bsecret_lair_(?:bundle|superdrop|collection)\b/.test(n)
    )
      return "secret_lair_bundle_box";
    if (line === "secret_lair") return "secret_lair_sleeve";
  }
  if (/\btins?\b/.test(n)) return "collector_tin";
  if (
    /\b(?:toolkit|starter collection|deck builder box|storage box|land station)\b/.test(
      n,
    ) ||
    /\bgift box$/.test(title?.trim().toLowerCase() ?? "") ||
    subtype === "deck_builders_toolkit"
  )
    return "toolkit_box";
  if (
    /\b(?:decks?|intro packs?)\b/.test(n) &&
    /\b(?:display|set of (?:[2-9]|[1-9]\d+))\b/.test(n)
  )
    return "multi_deck_display";
  if (
    line === "prerelease_pack" &&
    /\b(?:3[- ]booster|draft pack|blister pack|multipack)\b/.test(n)
  )
    return "draft_multipack";
  if (
    (line === "tournament_pack" || /\btournament pack\b/.test(n)) &&
    !/\b(?:display|case|carton|box)\b/.test(n)
  ) {
    // Storefronts sometimes resolve by title alone, without the set record.
    const modern =
      releaseYear !== undefined
        ? releaseYear >= 2003
        : /^(?:MRD|CHK|RAV|TSP|LRW|SHM|ALA)$/i.test(setCode ?? "") ||
          /^(?:mirrodin|champions of kamigawa|ravnica|time spiral|lorwyn|shadowmoor|shards of alara)\b/.test(n);
    return modern ? "modern_tournament_pack" : "vintage_deck_box";
  }
  if (line === "booster_box" && n.includes("collector")) {
    return "collector_display_box";
  }
  if (
    line === "precon_deck" &&
    (n.includes("planeswalker") || n.includes("intro pack"))
  ) {
    return "planeswalker_window_box";
  }
  // Some title-only listings have no release metadata. Restrict the fallback
  // to historical sets at the beginning of the title to avoid deck nicknames.
  if (
    line === "precon_deck" &&
    (releaseYear !== undefined
      ? releaseYear <= 2002
      : /^\b(?:199\d|200[0-2]|tempest|stronghold|exodus|urza's (?:saga|legacy|destiny)|mercadian masques|nemesis|prophecy|invasion|planeshift|apocalypse|odyssey|torment|judgment|onslaught|seventh edition)\b/.test(
          n,
        ))
  )
    return "vintage_deck_box";
  if (line === "theme_booster") {
    return "theme_booster";
  }
  if (
    (line === "box_set" || line === "precon_deck") &&
    n.includes("scene box")
  ) {
    return "scene_box";
  }
  if (
    (line === "box_set" || line === "anthology_box") &&
    (n.includes("from the vault") ||
      n.includes("signature spellbook") ||
      n.includes("spellbook"))
  ) {
    return "spellbook_vault";
  }
  return productLineToModelKind(line);
}

export function defaultFinishForProductLine(
  line: SealedProductLine,
): SealedSurfaceFinish {
  switch (line) {
    case "collector_booster":
    case "gift_bundle":
    case "secret_lair":
    case "promo_pack":
    case "box_set":
    case "anthology_box":
      return "collector_foil";
    case "prerelease_pack":
    case "commander_deck":
    case "bundle":
    case "multiplayer_box":
    case "duel_deck":
      return "satin";
    default:
      return "matte";
  }
}

export function defaultPackThicknessForProductLine(
  line: SealedProductLine,
): PackThickness {
  switch (line) {
    case "micro_booster":
    case "promo_pack":
      return "slim";
    case "theme_booster":
    case "jumpstart_booster":
      return "thick";
    default:
      return "standard";
  }
}

export interface SealedModelMetadata {
  readonly kind: SealedProductModelKind;
  readonly label: string;
  readonly retailBadge: string;
  readonly contentsLine: string;
  readonly coversLines: readonly SealedProductLine[];
  readonly supportsLidReveal: boolean;
}

export const SEALED_MODEL_CATALOG: readonly SealedModelMetadata[] = [
  {
    kind: "booster_pack",
    label: "Booster Pack",
    retailBadge: "PLAY BOOSTER",
    contentsLine: "14 MAGIC CARDS",
    coversLines: [
      "draft_booster",
      "play_booster",
      "set_booster",
      "collector_booster",
      "jumpstart_booster",
      "promo_pack",
      "micro_booster",
    ],
    supportsLidReveal: true,
  },
  {
    kind: "theme_booster",
    label: "Theme Booster (35-Card Hang-Pack)",
    retailBadge: "THEME BOOSTER",
    contentsLine: "35 THEME CARDS · GUSSETED HANG-PACK",
    coversLines: ["theme_booster"],
    supportsLidReveal: true,
  },
  {
    kind: "prerelease_pack",
    label: "Prerelease Pack",
    retailBadge: "PRERELEASE PACK",
    contentsLine: "6 PLAY BOOSTERS · FOIL PROMO · SPINDOWN D20",
    coversLines: ["prerelease_pack"],
    supportsLidReveal: true,
  },
  {
    kind: "booster_box",
    label: "Booster Display Box",
    retailBadge: "PLAY BOOSTER DISPLAY",
    contentsLine: "36 PLAY BOOSTERS · 14 CARDS PER PACK",
    coversLines: ["booster_box"],
    supportsLidReveal: true,
  },
  {
    kind: "collector_display_box",
    label: "Collector Booster Display",
    retailBadge: "COLLECTOR BOOSTER DISPLAY",
    contentsLine: "12 COLLECTOR BOOSTERS · 15 CARDS PER PACK",
    coversLines: ["booster_box"],
    supportsLidReveal: true,
  },
  {
    kind: "bundle_box",
    label: "Bundle / Fat Pack",
    retailBadge: "BUNDLE",
    contentsLine: "9 PLAY BOOSTERS · 30 LANDS · FOIL PROMO",
    coversLines: ["bundle", "gift_bundle"],
    supportsLidReveal: true,
  },
  {
    kind: "commander_precon_box",
    label: "Commander Precon Box",
    retailBadge: "COMMANDER DECK",
    contentsLine: "100-CARD READY DECK · 2-CARD COLLECTOR SAMPLE",
    coversLines: ["commander_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "planeswalker_window_box",
    label: "Planeswalker / Intro Pack Window Box",
    retailBadge: "PLANESWALKER DECK",
    contentsLine: "60-CARD READY DECK · 2 BOOSTERS",
    coversLines: ["precon_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "starter_kit_box",
    label: "Starter / Duel Dual-Deck Box",
    retailBadge: "DUAL-DECK SET",
    contentsLine: "2 READY-TO-PLAY 60-CARD DECKS",
    coversLines: ["starter_kit", "duel_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "secret_lair_sleeve",
    label: "Secret Lair Drop Sleeve",
    retailBadge: "SECRET LAIR DROP",
    contentsLine: "LIMITED FOIL COLLECTOR EDITION",
    coversLines: ["secret_lair"],
    supportsLidReveal: true,
  },
  {
    kind: "scene_box",
    label: "Scene Box (3×2 Panoramic Display)",
    retailBadge: "SCENE BOX",
    contentsLine: "6 FOIL SCENE CARDS · 3 BOOSTERS",
    coversLines: ["box_set"],
    supportsLidReveal: true,
  },
  {
    kind: "spellbook_vault",
    label: "From the Vault / Signature Spellbook",
    retailBadge: "SIGNATURE SPELLBOOK",
    contentsLine: "HARDCOVER FOIL COLLECTOR'S VAULT",
    coversLines: ["box_set", "anthology_box"],
    supportsLidReveal: true,
  },
  {
    kind: "collector_vault_box",
    label: "Collector Vault / Anthology",
    retailBadge: "COLLECTOR VAULT",
    contentsLine: "CURATED COLLECTOR EDITION · FOIL BOX",
    coversLines: ["box_set", "anthology_box"],
    supportsLidReveal: true,
  },
  {
    kind: "vintage_deck_box",
    label: "Starter / Tournament / Precon Tuck Box",
    retailBadge: "TOURNAMENT DECK",
    contentsLine: "60-75 CARDS · FLIP-TOP TUCK BOX",
    coversLines: ["tournament_pack", "precon_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "multiplayer_board_box",
    label: "Multiplayer / Draft Night Box",
    retailBadge: "MULTIPLAYER EDITION",
    contentsLine: "MULTI-DECK TRAY · BOOSTERS · OVERSIZED CARDS",
    coversLines: ["multiplayer_box"],
    supportsLidReveal: true,
  },
  {
    kind: "master_carton",
    label: "Sealed Master Case",
    retailBadge: "SEALED MASTER CASE",
    contentsLine: "6X DISPLAY BOXES · FACTORY SEALED CARTON",
    coversLines: ["sealed_case"],
    supportsLidReveal: true,
  },
  {
    kind: "modern_deck_box",
    label: "Modern Preconstructed Deck",
    retailBadge: "PRECONSTRUCTED DECK",
    contentsLine: "READY TO PLAY",
    coversLines: ["precon_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "draft_multipack",
    label: "Draft Multipack",
    retailBadge: "DRAFT PACK",
    contentsLine: "3 BOOSTER PACKS",
    coversLines: ["prerelease_pack"],
    supportsLidReveal: true,
  },
  {
    kind: "collector_tin",
    label: "Collector Tin",
    retailBadge: "COLLECTOR TIN",
    contentsLine: "HINGED METAL TIN",
    coversLines: ["box_set", "precon_deck", "duel_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "toolkit_box",
    label: "Toolkit / Storage Box",
    retailBadge: "DECK BUILDER'S TOOLKIT",
    contentsLine: "CARD STORAGE BOX",
    coversLines: ["bundle", "gift_bundle", "box_set", "precon_deck"],
    supportsLidReveal: true,
  },
  {
    kind: "multi_deck_display",
    label: "Multi-Deck Display",
    retailBadge: "DECK DISPLAY",
    contentsLine: "PRECONSTRUCTED DECKS",
    coversLines: [
      "commander_deck",
      "precon_deck",
      "starter_kit",
      "duel_deck",
      "tournament_pack",
      "multiplayer_box",
    ],
    supportsLidReveal: true,
  },
  {
    kind: "secret_lair_bundle_box",
    label: "Secret Lair Bundle Box",
    retailBadge: "SECRET LAIR BUNDLE",
    contentsLine: "MULTIPLE SECRET LAIR DROPS",
    coversLines: ["secret_lair"],
    supportsLidReveal: true,
  },
  {
    kind: "modern_tournament_pack",
    label: "Modern Tournament Pack",
    retailBadge: "TOURNAMENT PACK",
    contentsLine: "75 CARDS",
    coversLines: ["tournament_pack"],
    supportsLidReveal: true,
  },
] as const;
