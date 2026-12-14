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
  "rooms/arcane-sanctum/manifest.json",
  "rooms/arcane-sanctum/table.glb",
  "rooms/arcane-sanctum/vault.hdr",
  "rooms/blackthorn-hall/hall.hdr",
  "rooms/blackthorn-hall/manifest.json",
  "rooms/blackthorn-hall/table.glb",
  "rooms/jade-tea-house/court.hdr",
  "rooms/jade-tea-house/manifest.json",
  "rooms/jade-tea-house/table.glb",
  "rooms/last-lantern/manifest.json",
  "rooms/last-lantern/table.glb",
  "rooms/last-lantern/tavern.hdr",
  "rooms/sunlit-stacks/library.hdr",
  "rooms/sunlit-stacks/manifest.json",
  "rooms/sunlit-stacks/table.glb",
  "rooms/window-seat/manifest.json",
  "rooms/window-seat/table.glb",
  "rooms/window-seat/window.hdr",
  ...playmatRuntimeAssets,
] as const;
