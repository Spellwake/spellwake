/**
 * Official card images from Scryfall, built from the Scryfall card ID the
 * catalogue stores for every printing (`externalPrintingRef`). The server
 * builds the same links (`app.scryfall_image_url`); keep the two in step.
 */
const CARD_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** "normal" is the printed card; "art_crop" is its artwork alone. */
export type ScryfallImage = "normal" | "art_crop";

/** Secret Lair uses the shared star symbol on the SVG CDN. */
export function setSymbolImage(code: string): string {
  const symbol = code === "sld" ? "star" : code;
  return `https://svgs.scryfall.io/sets/${encodeURIComponent(symbol)}.svg`;
}

/** The image's address, or null for a reference that is not a Scryfall card ID. */
export function scryfallImage(
  externalPrintingRef: string,
  version: ScryfallImage,
  face: "front" | "back" = "front",
): string | null {
  const normalized = externalPrintingRef
    .trim()
    .replace(/^scryfall:/i, "")
    .toLowerCase();
  if (!CARD_ID.test(normalized)) return null;
  const [first = "", second = ""] = normalized;
  return `https://cards.scryfall.io/${version}/${face}/${first}/${second}/${normalized}.jpg`;
}

/** Converts any Scryfall full-card image URL (`/normal/`, `/large/`, etc.) to pure artwork (`/art_crop/`). */
export function toArtCropUrl(url: string | null | undefined): string | null {
  if (!url) return null;
  return url.replace(
    /\/(small|normal|large|png|border_crop)\/(front|back)\//,
    "/art_crop/$2/",
  );
}
