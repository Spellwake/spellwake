/**
 * Official card images from Scryfall, built from the Scryfall card ID the
 * catalogue stores for every printing (`externalPrintingRef`). The server
 * builds the same links (`app.scryfall_image_url`); keep the two in step.
 */
const CARD_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** "normal" is the printed card; "art_crop" is its artwork alone. */
export type ScryfallImage = "normal" | "art_crop";

/** Promo/prerelease sets (`pblb`, `pmid`, `pfdn`, ...) reuse their parent set's SVG on Scryfall CDN; only standalone 4-letter promo sets have their own SVG. */
const STANDALONE_P_SETS = new Set([
  "palp",
  "parl",
  "pcel",
  "pdrc",
  "pdtp",
  "pfnm",
  "pgpx",
  "pjas",
  "pjgp",
  "pjse",
  "plgm",
  "plst",
  "pmei",
  "pmps",
  "pnat",
  "ppre",
  "ppro",
  "pres",
  "prw2",
  "psus",
  "pvan",
  "pwos",
  "pwpn",
]);

/** Secret Lair and undated/year-coded/special promo sets without dedicated Scryfall SVGs use the shared star symbol. */
const YEAR_PROMO_SET = /^p[a-z]\d{2}$/;
const STAR_SYMBOL_SETS = new Set([
  "sld",
  "slp",
  "lmar",
  "rfin",
  "gdy",
  "p30h",
  "p30m",
  "psvc",
  "pmda",
]);

export function setSymbolImage(code: string): string {
  const lower = code.trim().toLowerCase();
  const symbol =
    STAR_SYMBOL_SETS.has(lower) || YEAR_PROMO_SET.test(lower)
      ? "star"
      : lower.length === 4 && lower.startsWith("p") && !STANDALONE_P_SETS.has(lower)
        ? lower.slice(1)
        : lower;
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
