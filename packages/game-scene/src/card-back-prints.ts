/** Linear paper maps are shared across the prints on each stock. */
const papers = {
  "locksmith": "satin",
  "the-bellows": "satin",
  "folded-peaks": "vellum",
  "porcelain-garden": "satin",
  "the-rookery": "vellum",
  "two-harbors": "vellum",
  "briar-hare": "cotton",
  "moon-gate": "vellum",
  "deep-sound": "vellum",
  "night-orchard": "cotton",
} as const;

export type CardBackPrint = keyof typeof papers;

export function isCardBackPrint(style: string | undefined): style is CardBackPrint {
  return style !== undefined && Object.hasOwn(papers, style);
}

export function printPaths(slug: CardBackPrint) {
  const stock = papers[slug];
  const base = "cosmetics/backs";
  return {
    color: `${base}/${slug}.webp`,
    normal: `${base}/maps/${stock}-normal.webp`,
    roughness: `${base}/maps/${stock}-roughness.webp`,
    satin: stock === "satin",
  };
}

export const cardBackPrintAssets = [...new Set(
  Object.keys(papers).filter(isCardBackPrint).flatMap((slug) => {
    const paths = printPaths(slug);
    return [paths.color, paths.normal, paths.roughness];
  }),
)];
