/**
 * Shared deck-builder card shape and lookup helpers.
 */
export type BuilderCard = {
  name: string;
  /** Optional alternate printing / flavor name (Godzilla reskin or Universes Within title). */
  flavorName?: string | null;
  faceUrl: string;
  /** Optional back-face URL for double-faced cards (Transform, MDFC, Battle, Reversible). */
  backUrl?: string | null;
  artUrl: string;
  /** Mana symbols in printed order, such as ["1", "R"]. */
  cost: readonly string[];
  manaValue: number;
  type: string;
  rules: string;
  /** Who painted this printing's artwork, or null when the source does not say. */
  artist: string | null;
  colors: readonly string[];
  /** Legality by lower-case format name, or null when the source has no record. */
  legality: Readonly<Record<string, string>> | null;
  /** Set code and collector number of this printing, or null when the source does not say. */
  printing: { set: string; number: string } | null;
  /** Optional finish (e.g. "nonfoil", "foil", "etched") when known from catalogue metadata. */
  finish?: string | null;
  /** Optional Scryfall/MTG layout ("normal", "split", "planar", "transform", etc.). */
  layout?: string | null;
  /** Optional Scryfall/MTGJSON promoTypes when known from catalogue metadata. */
  promoTypes?: readonly string[] | null;
  /** Optional card rarity ("common", "uncommon", "rare", "mythic") when known. */
  rarity?: string | null;
  /** Optional canonical color identity (includes basic land types & DFC back faces). */
  colorIdentity?: readonly string[] | null;
  /** True when this card or printing belongs to Universes Beyond. */
  isUniversesBeyond?: boolean;
  /** True when this card is on the official Commander Game Changers list. */
  isGameChanger?: boolean;
};
export type FormatLegality = "legal" | "not-legal" | "unknown";

const root = `${import.meta.env.BASE_URL}builder-preview/`;
const useRemoteManaSymbols = Boolean(
  import.meta.env["VITE_APPLICATION_API_URL"] || import.meta.env.DEV,
);
/** Card names are matched without regard to case or apostrophe style. */
export const cardKey = (name: string): string =>
  name.trim().replaceAll("’", "'").toLowerCase();
export const manaSymbolUrl = (symbol: string): string =>
  useRemoteManaSymbols
    ? `https://svgs.scryfall.io/card-symbols/${encodeURIComponent(symbol.replaceAll("/", ""))}.svg`
    : `${root}mana/${symbol.replaceAll("/", "-")}.svg`;

/** Reads the set and collector number out of a printing's catalogue address. */
export function printingFrom(
  source: string | undefined,
): BuilderCard["printing"] {
  const match = /\/card\/([a-z0-9]+)\/([^/?#]+)/i.exec(source ?? "");
  return match?.[1] && match[2]
    ? { set: match[1].toUpperCase(), number: decodeURIComponent(match[2]) }
    : null;
}

export type BuilderCatalogue = {
  cards: readonly BuilderCard[];
  find: (name: string) => BuilderCard | undefined;
};
