import * as THREE from "three";

/**
 * Booster pack print metadata types, product-tier inference, and shared opening
 * light sprites. All 3D wrapper textures are rendered by `baked-pack.ts` onto
 * the baked `booster_openable.glb` UV atlas.
 */
export type PackTier =
  | "draft"
  | "play"
  | "set"
  | "collector"
  | "jumpstart"
  | "vintage";

declare const __SPELLWAKE_LOCAL_PRINT_FONTS__: boolean;
export const localPrintFonts =
  typeof __SPELLWAKE_LOCAL_PRINT_FONTS__ !== "undefined" &&
  __SPELLWAKE_LOCAL_PRINT_FONTS__;

export type PackPalette = { hue: string; deep: string; glow: string };

export type PackPrint = {
  setName: string;
  setCode?: string;
  /** The product kind under the set's name, such as "Play Booster". Empty for none. */
  kind: string;
  palette: PackPalette;
  /** The set's official symbol as an SVG, or null where none is known. */
  symbolUrl: string | null;
  /** Typeface for the printed words. */
  serif: string;
  /** Full-bleed official Scryfall key artwork for this set, or null for foil-only fallback. */
  artUrl?: string | null;
  /** Product tier controlling foil roughness/metalness and shader sheen. */
  tier?: PackTier;
  /** Micro-caption under the product type, e.g. "14 CARDS". */
  cardCountText?: string;
};

/** Infers the booster product tier from a product label. */
export function inferPackTier(kind: string): PackTier {
  const lower = kind.toLowerCase();
  if (lower.includes("collector")) return "collector";
  if (lower.includes("draft")) return "draft";
  if (lower.trim() === "set" || /\bset\s+booster\b/.test(lower)) return "set";
  if (lower.includes("jumpstart")) return "jumpstart";
  if (
    lower.includes("vintage") ||
    lower.includes("alpha") ||
    lower.includes("beta") ||
    lower.includes("unlimited") ||
    lower.includes("revised") ||
    lower.includes("arabian") ||
    lower.includes("antiquities") ||
    lower.includes("legends")
  )
    return "vintage";
  return "play";
}

/** A soft round sprite for glows, light and shadow. */
export function softSprite(
  inner: string,
  outer: string,
  size = 128,
): THREE.CanvasTexture {
  const element = document.createElement("canvas");
  element.width = size;
  element.height = size;
  const context = element.getContext("2d");
  if (!context) throw new Error("A 2D canvas is needed for the pack's light.");
  const gradient = context.createRadialGradient(
    size / 2,
    size / 2,
    0,
    size / 2,
    size / 2,
    size / 2,
  );
  gradient.addColorStop(0, inner);
  gradient.addColorStop(1, outer);
  context.fillStyle = gradient;
  context.fillRect(0, 0, size, size);
  const map = new THREE.CanvasTexture(element);
  map.colorSpace = THREE.SRGBColorSpace;
  return map;
}

/** A tall soft ray, brightest at its base, for light leaving the pack. */
export function raySprite(): THREE.CanvasTexture {
  const element = document.createElement("canvas");
  element.width = 64;
  element.height = 256;
  const context = element.getContext("2d");
  if (!context) throw new Error("A 2D canvas is needed for the pack's light.");
  const across = context.createLinearGradient(0, 0, 64, 0);
  across.addColorStop(0, "rgba(255,255,255,0)");
  across.addColorStop(0.5, "rgba(255,255,255,1)");
  across.addColorStop(1, "rgba(255,255,255,0)");
  context.fillStyle = across;
  context.fillRect(0, 0, 64, 256);
  context.globalCompositeOperation = "destination-in";
  const along = context.createLinearGradient(0, 256, 0, 0);
  along.addColorStop(0, "rgba(0,0,0,1)");
  along.addColorStop(0.15, "rgba(0,0,0,0.85)");
  along.addColorStop(1, "rgba(0,0,0,0)");
  context.fillStyle = along;
  context.fillRect(0, 0, 64, 256);
  const map = new THREE.CanvasTexture(element);
  map.colorSpace = THREE.SRGBColorSpace;
  return map;
}
