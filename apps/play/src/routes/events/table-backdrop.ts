import {
  useFormatShowcaseCard,
  useSetShowcaseArt,
} from "../packs/pack-assets";
import type { TableSummary } from "./tables-types";

const FORMAT_NAME_TO_SCRYFALL: Readonly<Record<string, string>> = {
  standard: "standard",
  "future standard": "future",
  future: "future",
  modern: "modern",
  "pre-fire modern": "pre-fire-modern",
  crucible: "crucible",
  pioneer: "pioneer",
  pauper: "pauper",
  premodern: "premodern",
  legacy: "legacy",
  vintage: "vintage",
  commander: "commander",
  "canadian highlander": "canadian-highlander",
  "duel commander": "duel",
  "pauper commander": "paupercommander",
  "old school 93/94": "oldschool",
  oathbreaker: "oathbreaker",
  predh: "predh",
  "penny dreadful": "penny",
  "tiny leaders reborn": "tlr",
  "tiny leaders": "tlr",
  tlr: "tlr",
};

const TITLE_SET_PATTERNS: ReadonlyArray<readonly [RegExp, string]> = [
  [/\bfoundations\b/i, "FDN"],
  [/\bkaladesh\b/i, "KLD"],
  [/\bun-?set\b|\bunfinity\b/i, "UNF"],
  [/\bunglued\b/i, "UGL"],
  [/\bunhinged\b/i, "UNH"],
  [/\bduskmourn\b/i, "DSK"],
  [/\bbloomburrow\b/i, "BLB"],
  [/\bkhans\b/i, "KTK"],
  [/\bmodern horizons 3\b|\bmh3\b/i, "MH3"],
  [/\btarkir\b/i, "TDM"],
  [/\baetherdrift\b/i, "DFT"],
  [/\bfinal fantasy\b/i, "FIN"],
  [/\bedge of eternities\b/i, "EOE"],
  [/\binnistrad\b/i, "INR"],
];

function resolveScryfallFormat(formatName: string | null): string | null {
  if (!formatName) return null;
  const normalized = formatName.trim().toLowerCase();
  return FORMAT_NAME_TO_SCRYFALL[normalized] ?? normalized;
}

function inferLimitedSetCode(title: string): string | null {
  for (const [pattern, code] of TITLE_SET_PATTERNS) {
    if (pattern.test(title)) return code;
  }
  return null;
}

/**
 * Resolves the atmospheric `art_crop` backdrop URL for a selected table using
 * Spellwake's canonical EDHREC/iconic format showcase lookup (for Constructed)
 * or set showcase lookup (for Limited/Cube).
 */
export function useTableBackdropArt(
  table: Pick<TableSummary, "cardSource" | "setCode" | "title"> | null,
  formatName: string | null,
): string | null {
  const isConstructed = Boolean(table && table.cardSource === "constructed");
  const scryfallFormat = isConstructed
    ? resolveScryfallFormat(formatName)
    : null;
  const useFormatLookup = Boolean(table && isConstructed && scryfallFormat);
  const setCode =
    table && !useFormatLookup
      ? table.setCode?.trim().toUpperCase() || inferLimitedSetCode(table.title)
      : null;

  const formatCard = useFormatShowcaseCard(scryfallFormat, useFormatLookup);
  const setShowcase = useSetShowcaseArt(setCode, Boolean(setCode));

  if (!table) return null;
  if (useFormatLookup) return formatCard.artUrl;
  return setShowcase.artUrl;
}
