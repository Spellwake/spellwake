import { midnightPrintAssets } from "@spellwake/game-scene/midnight-prints";
import { patreonPrintAssets } from "@spellwake/game-scene/patreon-prints";
import { PLAYMAT_EFFECT_MAPS } from "spellwake-renderer-benchmark/playmat-effects";
import { cardBackPrintAssets } from "@spellwake/game-scene/card-back-prints";
import { ART_PLAYMAT_MAPS, MATERIAL_PLAYMATS, playmatMaterialPaths } from "spellwake-renderer-benchmark/playmats";
import { sleeveAssets } from "./sleeve-assets";
import { crucibleArtPath, crucibleArtWidths } from "../src/data/crucible-art";

export const portraitSealIds = [
  "default-unbadged",
  "ranked-bronze-4",
  "ranked-bronze-3",
  "ranked-bronze-2",
  "ranked-bronze-1",
  "ranked-silver-4",
  "ranked-silver-3",
  "ranked-silver-2",
  "ranked-silver-1",
  "ranked-gold-4",
  "ranked-gold-3",
  "ranked-gold-2",
  "ranked-gold-1",
  "ranked-platinum-4",
  "ranked-platinum-3",
  "ranked-platinum-2",
  "ranked-platinum-1",
  "ranked-diamond-4",
  "ranked-diamond-3",
  "ranked-diamond-2",
  "ranked-diamond-1",
  "ranked-mythic",
  "patreon-initiate",
  "patreon-adept",
  "patreon-mage",
  "patreon-archmage",
  "patreon-benefactor",
] as const;

export const portraitSealAppAssets = [
  "seals/2d/manifest.json",
  ...portraitSealIds.map((id) => `seals/2d/${id}.webp` as const),
  ...portraitSealIds.map((id) => `seals/glb/${id}.glb` as const),
] as const;

/** Site branding is separate from the package root SVG used by native icon builds. */
export const siteBrandAssets = [
  "logo.svg",
  "logo-morph.json",
  "logo-step.json",
  "logo-morph.webp",
  "logo-morph.webm",
  "favicon-32x32.png",
  "apple-touch-icon.png",
  "icon-192.png",
  "icon-512.png",
  "og-image.png",
] as const;

/** Application UI artwork packaged under `app/` in the pinned runtime asset snapshot. */
const playmatMaterials = ["pm_neoprene_jersey", "pm_casino_felt", "pm_edge_merrowed"] as const;

export const appAssets = [
  "music/the-sleeping-kingdom.mp3",
  "music/ink-and-ivory.mp3",
  "music/searching.mp3",
  "music/soulbind.mp3",
  "music/play-out.mp3",
  "music/a-quiet-war.mp3",
  "effects/selection.wav",
  "effects/menu-open.wav",
  "effects/unseal.wav",
  "effects/reveal.wav",
  "effects/card-draw.wav",
  "effects/land-play.wav",
  "effects/spell-cast.wav",
  "card-icons.json",
  ...crucibleArtWidths.map(crucibleArtPath),
  ...sleeveAssets,
  ...midnightPrintAssets,
  ...patreonPrintAssets,
  "cosmetics/wear/paper.webp",
  "cosmetics/wear/film.webp",
  ...cardBackPrintAssets,
  ...PLAYMAT_EFFECT_MAPS,
  ...playmatMaterials.flatMap((surface) =>
    (["normal", "roughness", "ao"] as const).map(
      (map) => `materials/playmats/${surface}_${map}.png` as const,
    ),
  ),
  ...Object.values(ART_PLAYMAT_MAPS),
  ...MATERIAL_PLAYMATS.flatMap(({ slug }) => Object.values(playmatMaterialPaths(slug))),
  ...(["W", "U", "B", "R", "G", "C"] as const).map(
    (color) => `mana-symbols/${color}.svg` as const,
  ),
  "models/sealed/board.png",
  "models/sealed/brass.png",
  "models/sealed/editions.json",
  "models/sealed/flock.png",
  "models/sealed/foil-opening.bin",
  "models/sealed/foil_grain.png",
  "models/sealed/linen.png",
  "models/sealed/booster_ao_baked.png",
  "models/sealed/booster_box.glb",
  "models/sealed/booster_normal_baked.png",
  "models/sealed/booster_openable.glb",
  "models/sealed/bundle_box.glb",
  "models/sealed/collector_display_box.glb",
  "models/sealed/collector_vault_box.glb",
  "models/sealed/commander_precon_box.glb",
  "models/sealed/master_carton.glb",
  "models/sealed/multiplayer_board_box.glb",
  "models/sealed/planeswalker_window_box.glb",
  "models/sealed/prerelease_pack.glb",
  "models/sealed/scene_box.glb",
  "models/sealed/secret_lair_sleeve.glb",
  "models/sealed/spellbook_vault.glb",
  "models/sealed/starter_kit_box.glb",
  "models/sealed/theme_booster.glb",
  "models/sealed/vintage_deck_box.glb",
  "cosmetics/sleeves/clear.webp",
  ...(
    [
      "emerald_dual_matte",
      "prismatic_holo",
    ] as const
  ).flatMap(
    (id) =>
      [
        `cosmetics/sleeves/${id}.svg`,
        `cosmetics/sleeves/${id}.png`,
        `cosmetics/sleeves/${id}.webp`,
      ] as const,
  ),
  "cosmetics/foils/confetti.bin",
  "cosmetics/foils/double_rainbow.bin",
  "cosmetics/foils/etched.bin",
  "cosmetics/foils/first_place.bin",
  "cosmetics/foils/fractured.bin",
  "cosmetics/foils/galaxy.bin",
  "cosmetics/foils/gilded.bin",
  "cosmetics/foils/halo.bin",
  "cosmetics/foils/mana.bin",
  "cosmetics/foils/neon_ink.bin",
  "cosmetics/foils/oil_slick.bin",
  "cosmetics/foils/pattern_foil.bin",
  "cosmetics/foils/raised_foil.bin",
  "cosmetics/foils/ripple.bin",
  "cosmetics/foils/silver_scroll.bin",
  "cosmetics/foils/spectrum.bin",
  "cosmetics/foils/surge.bin",
  "cosmetics/foils/textured.bin",
  "cosmetics/foils/traditional.bin",
  "cosmetics/pets/wick/flow.bin",
  "cosmetics/pets/cinder/model.bin",
  "cosmetics/pets/cinder/shadow.bin",
  "cosmetics/pets/cinder/breath.bin",
  "cosmetics/pets/cinder/tail.bin",
  "cosmetics/pets/rattle/model.bin",
  "cosmetics/pets/rattle/shadow.bin",
  "cosmetics/pets/gilt/model.bin",
  "cosmetics/pets/gilt/shadow.bin",
  "cosmetics/pets/thistle/model.bin",
  "cosmetics/pets/thistle/shadow.bin",
  "cosmetics/pets/hollow/flow.bin",
  "cosmetics/pets/bracken/model.bin",
  "cosmetics/pets/opal/model.bin",
  "cosmetics/pets/vesper/model.bin",
  ...siteBrandAssets,
  "coin.webp",
  "models/deck-box-leather.glb",
  // What the deck box paints its faces from; without them every box is blank.
  "materials/leather-color.jpg",
  "materials/leather-normal.jpg",
  "materials/leather-roughness.jpg",
  "entry/apple.svg",
  "entry/discord.svg",
  "entry/google.svg",
  "fonts/albert-sans.woff2",
  "fonts/albert-sans-OFL.txt",
  "fonts/lora.woff2",
  "fonts/lora-OFL.txt",
  "account/patreon.svg",
  ...portraitSealAppAssets,
] as const;

/**
 * Private runtime card typography pack (`.woff2`) stored in `Spellwake/spellwake-assets`
 * (`~/.cache/sw-app-runtime/fonts/cards/`) for Spellwake's custom card frame compositor.
 */
export const cardTypographyAssets = [
  "fonts/cards/beleren-bold.woff2",
  "fonts/cards/beleren-sc.woff2",
  "fonts/cards/mplantin.woff2",
  "fonts/cards/mplantin-italic.woff2",
  "fonts/cards/mplantin-bold.woff2",
  "fonts/cards/gotham-medium.woff2",
  "fonts/cards/goudy-medieval.woff2",
] as const;
