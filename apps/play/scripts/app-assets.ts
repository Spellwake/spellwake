/**
 * Application UI artwork packaged under `app/` in the pinned runtime asset
 * snapshot (beside `logo.svg` and `tabletop/cards/spellwake-sleeve-midnight.svg`).
 */
export const appAssets = [
  "coin.svg",
  "favicon-32x32.png",
  "apple-touch-icon.png",
  "icon-192.png",
  "icon-512.png",
  "og-image.png",
  "models/deck-box-leather.glb",
  // What the deck box paints its faces from; without them every box is blank.
  "materials/leather-color.jpg",
  "materials/leather-normal.jpg",
  "materials/leather-roughness.jpg",
  "mana-symbols/W.svg",
  "mana-symbols/U.svg",
  "mana-symbols/B.svg",
  "mana-symbols/R.svg",
  "mana-symbols/G.svg",
  "mana-symbols/C.svg",
  "entry/apple.svg",
  "entry/discord.svg",
  "entry/google.svg",
  "fonts/albert-sans.woff2",
  "fonts/albert-sans-OFL.txt",
  "fonts/lora.woff2",
  "fonts/lora-OFL.txt",
  "account/patreon.svg",
  "ranks/unranked.svg",
  "ranks/bronze.svg",
  "ranks/silver.svg",
  "ranks/gold.svg",
  "ranks/platinum.svg",
  "ranks/diamond.svg",
  "ranks/mythic.svg",
] as const;

/**
 * Locked 27-seal portrait frame assets (27 baked 512px 2D WebPs + 27 normalized
 * 3D GLBs) exported to `Spellwake/spellwake-assets` at revision
 * `dcf13165ab2846404c15aea5d8e69bc0c7f280d4` under `approved/app-runtime/app/seals/`.
 * Append to `appAssets` (and retire the legacy `ranks/*.svg` entries above) once
 * `apps/play/release-assets.json` pins that asset revision.
 */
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
  ...portraitSealIds.map((id) => `seals/2d/${id}.webp` as const),
  ...portraitSealIds.map((id) => `seals/glb/${id}.glb` as const),
] as const;
