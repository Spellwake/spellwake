/**
 * Approved raster playmat artwork exported to `Spellwake/spellwake-assets`
 * under `approved/app-runtime/tabletop/playmats/`.
 */
export const playmatRuntimeAssets = [
  "playmats/windswept-castle.jpg",
  "playmats/dragon-and-tiger.jpg",
  "playmats/twilight-in-the-wilderness.jpg",
  "playmats/rocky-wooded-landscape.jpg",
  "playmats/landscape-with-castle-and-shepherds.jpg",
  "playmats/landscape-with-a-windmill.jpg",
  "playmats/water-lily-pond.jpg",
  "playmats/branch-hill-pond.jpg",
  "playmats/under-the-wave-off-kanagawa.jpg",
  "playmats/marine.jpg",
  "playmats/boats-at-berck-sur-mer.jpg",
  "playmats/mount-vesuvius-at-midnight.jpg",
  "playmats/burning-of-houses-of-parliament.jpg",
  "playmats/rocky-mountains-landers-peak.jpg",
  "playmats/northeaster.jpg",
  "playmats/tiger-in-bamboo.jpg",
  "playmats/barks-fleeing-before-the-storm.jpg",
  "playmats/cliff-walk-at-pourville.jpg",
  "playmats/the-poets-garden.jpg",
  "playmats/poppy-field-giverny.jpg",
  "playmats/the-petite-creuse-river.jpg",
] as const;

/** Exact tabletop artwork shipped from the pinned runtime asset package. */
export const runtimeAssets = [
  "rooms/catalog.json",
  "rooms/window-seat/manifest.json",
  "rooms/window-seat/table.glb",
  "rooms/window-seat/window.hdr",
  ...playmatRuntimeAssets,
] as const;
