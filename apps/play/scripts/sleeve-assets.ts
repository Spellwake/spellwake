import { premiumPrintAssets } from "@spellwake/game-scene/premium-prints";
import { sleeveFilmPaths } from "spellwake-renderer-benchmark/sleeve-film";

/** Collector and Gilded card-back PBR maps. Specialty uses its own pressed panels. */
const collectorMaterials = [
  "obsidian_kintsugi",
  "spellwake_gilded_flagship",
] as const;

const channels = ["albedo", "normal", "metallic", "roughness", "ao"] as const;

export const sleeveAssets = [
  ...premiumPrintAssets,
  ...sleeveFilmPaths("matte"),
  ...sleeveFilmPaths("gloss"),
  ...collectorMaterials.flatMap((name) =>
    channels.map((channel) => `materials/sleeves/premium/${name}_${channel}.png` as const),
  ),
] as const;
