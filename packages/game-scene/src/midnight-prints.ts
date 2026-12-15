export type MidnightSurface = "matte" | "gloss" | "back";

/** Both sleeve finishes share one die. The card back has a separate engraved plate. */
export function midnightPrintPaths(surface: MidnightSurface) {
  const base = "cosmetics/midnight/";
  const plate = surface === "back" ? "back" : "sleeve";
  return {
    ink: base + plate + "-ink.webp",
    relief: base + plate + "-relief.webp",
    leaf: base + surface + "-leaf.webp",
  };
}

export const midnightPrintAssets = [
  ...Object.values(midnightPrintPaths("matte")),
  midnightPrintPaths("gloss").leaf,
  ...Object.values(midnightPrintPaths("back")),
];
