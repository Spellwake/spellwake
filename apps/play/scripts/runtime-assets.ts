/**
 * Approved raster playmat artwork exported to `Spellwake/spellwake-assets`
 * under `approved/app-runtime/tabletop/playmats/`.
 */
export const playmatRuntimeAssets = [
  "playmats/windswept-castle.webp",
  "playmats/dragon-and-tiger.webp",
  "playmats/twilight-in-the-wilderness.webp",
  "playmats/rocky-wooded-landscape.webp",
  "playmats/landscape-with-castle-and-shepherds.webp",
  "playmats/landscape-with-a-windmill.webp",
  "playmats/water-lily-pond.webp",
  "playmats/branch-hill-pond.webp",
  "playmats/under-the-wave-off-kanagawa.webp",
  "playmats/marine.webp",
  "playmats/boats-at-berck-sur-mer.webp",
  "playmats/mount-vesuvius-at-midnight.webp",
  "playmats/burning-of-houses-of-parliament.webp",
  "playmats/rocky-mountains-landers-peak.webp",
  "playmats/northeaster.webp",
  "playmats/tiger-in-bamboo.webp",
  "playmats/barks-fleeing-before-the-storm.webp",
  "playmats/cliff-walk-at-pourville.webp",
  "playmats/the-poets-garden.webp",
  "playmats/poppy-field-giverny.webp",
  "playmats/the-petite-creuse-river.webp",
] as const;

/** Exact tabletop artwork shipped from the pinned runtime asset package. */
export const runtimeAssets = [
  "rooms/catalog.json",
  "rooms/alchemist-workshop/manifest.json",
  "rooms/alchemist-workshop/table.glb",
  "rooms/alchemist-workshop/vault.hdr",
  "rooms/arcane-sanctum/manifest.json",
  "rooms/arcane-sanctum/table.glb",
  "rooms/arcane-sanctum/vault.hdr",
  "rooms/cartographers-cabin/manifest.json",
  "rooms/cartographers-cabin/table.glb",
  "rooms/cartographers-cabin/vault.hdr",
  "rooms/clockmakers-loft/manifest.json",
  "rooms/clockmakers-loft/table.glb",
  "rooms/clockmakers-loft/vault.hdr",
  "rooms/dragons-vault/manifest.json",
  "rooms/dragons-vault/table.glb",
  "rooms/dragons-vault/vault.hdr",
  "rooms/moonveil-shrine/manifest.json",
  "rooms/moonveil-shrine/table.glb",
  "rooms/moonveil-shrine/vault.hdr",
  "rooms/the-glasshouse/manifest.json",
  "rooms/the-glasshouse/table.glb",
  "rooms/the-glasshouse/vault.hdr",
  ...playmatRuntimeAssets,
] as const;
