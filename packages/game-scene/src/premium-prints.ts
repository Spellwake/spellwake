// Both glass designs share their finish but have distinct artwork and ownership.
const prints = {
  ruby_mirror_gloss: "ruby",
  gunmetal_brass: "brushed",
  celestial_astrolabe: "gold",
  blood_ruby_lacquer: "lacquer",
  cathedral_stained: "glass",
  prism_mosaic: "glass",
  verdant_sanctuary: "velvet",
  opaline_nacre: "nacre",
} as const;

export function premiumPrintPaths(slug?: string) {
  if (!slug || !Object.hasOwn(prints, slug)) return null;
  const base = `materials/sleeves/prints/${slug}`;
  return {
    finish: prints[slug as keyof typeof prints],
    ink: base + "-ink.webp",
    relief: base + "-relief.webp",
    leaf: base + "-leaf.webp",
  };
}

export type PremiumPrint = NonNullable<ReturnType<typeof premiumPrintPaths>>;

export const premiumPrintAssets = [
  "materials/sleeves/prints/gilded_foil_obsidian-ink.webp",
  "materials/sleeves/prints/gilded_foil_obsidian-relief.webp",
  ...Object.keys(prints).flatMap((slug) => {
    const { ink, relief, leaf } = premiumPrintPaths(slug)!;
    return [ink, relief, leaf];
  }),
];
