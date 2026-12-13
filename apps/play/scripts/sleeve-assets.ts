import { sleeveFilmPaths } from "spellwake-renderer-benchmark/sleeve-film";

/** Collector and Gilded card-back PBR maps. Specialty uses its own pressed panels. */
const collectorMaterials = [
  "blood_ruby_lacquer",
  "cathedral_stained",
  "celestial_astrolabe",
  "obsidian_kintsugi",
  "opaline_nacre",
  "verdant_sanctuary",
  "spellwake_gilded_flagship",
] as const;

const channels = ["albedo", "normal", "metallic", "roughness", "ao"] as const;

export const sleeveAssets = [
  ...sleeveFilmPaths("matte"),
  ...sleeveFilmPaths("gloss"),
  ...collectorMaterials.flatMap((name) =>
    channels.map((channel) => `materials/sleeves/premium/${name}_${channel}.png` as const),
  ),
] as const;
