import type { CardMetadata } from "@spellwake/application-contracts";
import type { CardColor } from "../collection/card-sources";
import { resolveBackFaceUrl } from "../cosmetics/card-foils";
import type { BuilderCard } from "./builder-catalogue";
import { scryfallImage, toArtCropUrl } from "./scryfall-images";

const COLOR_SET = new Set<string>(["W", "U", "B", "R", "G"]);

export interface ParsedCardCharacteristics {
  manaCost: string;
  cost: string[];
  manaValue: number | null;
  typeLine: string | null;
  rulesText: string | null;
  colors: CardColor[] | null;
  colorIdentity: CardColor[] | null;
  artist: string | null;
  collectorNumber: string | null;
}

const COLOR_NAME_TO_CODE: Record<string, CardColor> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
};

function parseColors(raw: unknown): CardColor[] | null {
  if (!Array.isArray(raw)) return null;
  const out: CardColor[] = [];
  for (const item of raw) {
    if (typeof item !== "string") continue;
    const upper = item.trim().toUpperCase();
    const mapped = COLOR_SET.has(upper)
      ? (upper as CardColor)
      : COLOR_NAME_TO_CODE[item.trim().toLowerCase()];
    if (mapped && !out.includes(mapped)) out.push(mapped);
  }
  return out;
}

export function parseManaCostSymbols(manaCost: string): string[] {
  if (manaCost.includes("//")) {
    const halves = manaCost
      .split(/\s*\/\/\s*/)
      .map((half) =>
        Array.from(
          half.matchAll(/\{([^}]+)\}/g),
          (match) => match[1]?.trim() ?? "",
        ).filter(Boolean),
      )
      .filter((syms) => syms.length > 0);
    if (halves.length > 1) {
      const out: string[] = [];
      halves.forEach((syms, idx) => {
        if (idx > 0) out.push("//");
        out.push(...syms);
      });
      return out;
    }
  }
  return Array.from(
    manaCost.matchAll(/\{([^}]+)\}/g),
    (match) => match[1]?.trim() ?? "",
  ).filter(Boolean);
}

export function manaValueFromSymbols(symbols: readonly string[]): number {
  let total = 0;
  for (const sym of symbols) {
    if (sym === "//") continue;
    if (/^\d+$/.test(sym)) {
      total += Number(sym);
    } else if (sym === "X" || sym === "Y" || sym === "Z") {
      continue;
    } else if (sym.includes("/")) {
      const parts = sym.split("/");
      const numeric = parts.find((part) => /^\d+$/.test(part));
      total += numeric ? Number(numeric) : 1;
    } else {
      total += 1;
    }
  }
  return total;
}

export function colorsFromSymbols(symbols: readonly string[]): CardColor[] {
  const out: CardColor[] = [];
  for (const sym of symbols) {
    if (sym === "//") continue;
    for (const part of sym.toUpperCase().split("/")) {
      if (COLOR_SET.has(part) && !out.includes(part as CardColor)) {
        out.push(part as CardColor);
      }
    }
  }
  return out;
}

/**
 * Safely extracts structured card characteristics from a `CardMetadata` record.
 * Handles JSON-encoded `characteristicsRef`, plain type lines, or minimal refs.
 */
export function parseCardCharacteristics(
  meta: CardMetadata,
): ParsedCardCharacteristics {
  let manaCost = "";
  let manaValue: number | null = null;
  let typeLine: string | null = null;
  let rulesText: string | null = meta.rulesTextRef ?? null;
  let colors: CardColor[] | null = null;
  let colorIdentity: CardColor[] | null = null;
  let artist: string | null = null;
  let collectorNumber: string | null = null;

  const firstRef = meta.faces[0]?.characteristicsRef?.trim() ?? "";
  if (firstRef.startsWith("{")) {
    try {
      const parsed = JSON.parse(firstRef) as Record<string, unknown>;
      if (typeof parsed["mana_cost"] === "string") manaCost = parsed["mana_cost"];
      else if (typeof parsed["manaCost"] === "string") manaCost = parsed["manaCost"];

      if (typeof parsed["cmc"] === "number" && Number.isFinite(parsed["cmc"])) {
        manaValue = parsed["cmc"];
      } else if (
        typeof parsed["mana_value"] === "number" &&
        Number.isFinite(parsed["mana_value"])
      ) {
        manaValue = parsed["mana_value"];
      } else if (
        typeof parsed["manaValue"] === "number" &&
        Number.isFinite(parsed["manaValue"])
      ) {
        manaValue = parsed["manaValue"];
      }

      if (typeof parsed["type_line"] === "string") typeLine = parsed["type_line"];
      else if (typeof parsed["typeLine"] === "string") typeLine = parsed["typeLine"];
      else if (typeof parsed["type"] === "string") typeLine = parsed["type"];

      if (typeof parsed["oracle_text"] === "string") rulesText = parsed["oracle_text"];
      else if (typeof parsed["oracleText"] === "string") rulesText = parsed["oracleText"];
      else if (typeof parsed["rules"] === "string") rulesText = parsed["rules"];

      colors = parseColors(parsed["colors"]);
      colorIdentity =
        parseColors(parsed["color_identity"]) ??
        parseColors(parsed["colorIdentity"]);

      if (typeof parsed["artist"] === "string") artist = parsed["artist"];
      if (typeof parsed["collector_number"] === "string") {
        collectorNumber = parsed["collector_number"];
      } else if (typeof parsed["collectorNumber"] === "string") {
        collectorNumber = parsed["collectorNumber"];
      }
    } catch {
      // Non-JSON characteristicsRef: fall back to safe defaults.
    }
  }

  const cost = parseManaCostSymbols(manaCost);
  if (manaValue === null && cost.length > 0) {
    manaValue = manaValueFromSymbols(cost);
  }
  if (colors === null && cost.length > 0) {
    colors = colorsFromSymbols(cost);
  }
  if (colorIdentity === null && colors !== null) {
    colorIdentity = [...colors];
  }

  return {
    manaCost,
    cost,
    manaValue,
    typeLine,
    rulesText,
    colors,
    colorIdentity,
    artist,
    collectorNumber,
  };
}

/**
 * Maps a connected `CardMetadata` record into the `BuilderCard` shape used by
 * the deck builder inspector, grouping, sorting, and legality badges.
 */
export function builderCardFromMetadata(meta: CardMetadata): BuilderCard {
  const chars = parseCardCharacteristics(meta);
  const faceUrl =
    scryfallImage(meta.externalPrintingRef, "normal") ?? meta.imageUrl ?? "";
  const artUrl =
    scryfallImage(meta.externalPrintingRef, "art_crop") ??
    toArtCropUrl(faceUrl) ??
    faceUrl;

  const legalities: Record<string, string> = {};
  for (const [formatKey, value] of Object.entries(meta.legalities)) {
    legalities[formatKey.toLowerCase()] = value.toLowerCase();
  }

  const backUrl = resolveBackFaceUrl({
    externalPrintingRef: meta.externalPrintingRef,
    layout: meta.layout,
    imageUrl: faceUrl,
  });

  return {
    name: meta.name,
    ...(meta.flavorName ? { flavorName: meta.flavorName } : {}),
    faceUrl,
    ...(backUrl ? { backUrl } : {}),
    artUrl,
    cost: chars.cost,
    manaValue: chars.manaValue ?? 0,
    type: chars.typeLine ?? "Card",
    rules: chars.rulesText ?? "",
    artist: chars.artist,
    colors: chars.colors ?? [],
    legality: Object.keys(legalities).length > 0 ? legalities : null,
    printing: chars.collectorNumber
      ? { set: meta.setCode.toUpperCase(), number: chars.collectorNumber }
      : null,
    finish: meta.finish ?? null,
    layout: meta.layout ?? null,
    rarity: meta.rarity ?? null,
    colorIdentity: chars.colorIdentity,
    ...(meta.isUniversesBeyond != null
      ? { isUniversesBeyond: meta.isUniversesBeyond }
      : {}),
    ...(meta.isGameChanger != null
      ? { isGameChanger: meta.isGameChanger }
      : {}),
  };
}

/** Maps known backend format slugs to human-readable format names. */
const FORMAT_SLUG_LABELS: Record<string, string> = {
  paupercommander: "Pauper Commander",
  "pre-fire-modern": "Pre-FIRE Modern",
  crucible: "Crucible",
  "canadian-highlander": "Canadian Highlander",
  canadianhighlander: "Canadian Highlander",
  oldschool: "Old School",
  predh: "PreDH",
  cedh: "cEDH",
  duel: "Duel Commander",
  timeless: "Timeless",
  historic: "Historic",
  pioneer: "Pioneer",
  modern: "Modern",
  legacy: "Legacy",
  vintage: "Vintage",
  standard: "Standard",
  commander: "Commander",
  pauper: "Pauper",
  brawl: "Brawl",
  alchemy: "Alchemy",
  penny: "Penny Dreadful",
  oathbreaker: "Oathbreaker",
  tlr: "Tiny Leaders Reborn",
  future: "Future Standard",
};

export function formatDisplayNameFromSlug(slug: string): string {
  const lower = slug.trim().toLowerCase();
  const known = FORMAT_SLUG_LABELS[lower];
  if (known) return known;
  return lower
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

const FORMAT_NAME_ALIASES: Record<string, readonly string[]> = {
  "duel commander": ["duel", "duelcommander"],
  "old school 93/94": ["oldschool", "old-school-93-94"],
  "old school": ["oldschool"],
  "penny dreadful": ["penny", "pennydreadful"],
  "pauper commander": ["paupercommander", "pauper-commander"],
  "pre-fire modern": ["pre-fire-modern", "prefiremodern"],
  crucible: ["crucible"],
  "canadian highlander": ["canadian-highlander", "canadianhighlander", "vintage"],
  "tiny leaders reborn": ["tlr", "tinyleadersreborn", "tiny-leaders-reborn"],
  "tiny leaders": ["tlr"],
  "future standard": ["future"],
};

/**
 * Looks up legality for a format name across raw lowercase, hyphenated,
 * compact alphanumeric, and known Scryfall slug aliases (e.g. "Duel Commander" -> "duel").
 */
export function lookupFormatLegality(
  legality: Readonly<Record<string, string>> | null | undefined,
  formatName: string,
): "legal" | "not-legal" | "unknown" {
  if (!legality) return "unknown";
  const lower = formatName.trim().toLowerCase();
  const hyphen = lower.replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
  const compact = lower.replace(/[^a-z0-9]+/g, "");
  let record =
    legality[lower] ?? legality[hyphen] ?? legality[compact] ?? undefined;
  if (record === undefined) {
    for (const alias of FORMAT_NAME_ALIASES[lower] ?? []) {
      if (legality[alias] !== undefined) {
        record = legality[alias];
        break;
      }
    }
  }
  if (record === undefined) {
    return Object.keys(legality).length > 0 ? "not-legal" : "unknown";
  }
  return record === "legal" || record === "restricted" ? "legal" : "not-legal";
}

/** Matches a builder color filter label ("All", "White", "Colorless", etc.) against a card. */
export function matchesBuilderColorFilter(
  card: Pick<BuilderCard, "colors" | "type" | "cost"> | undefined,
  colorLabel: string,
): boolean {
  if (colorLabel === "All") return true;
  if (!card) return false;
  if (colorLabel === "Colorless") {
    // Unknown/unparsed metadata (type === "Card" and empty cost) is not assumed colorless.
    if (card.type === "Card" && card.cost.length === 0) return false;
    return card.colors.length === 0;
  }
  const code = COLOR_NAME_TO_CODE[colorLabel.toLowerCase()];
  if (!code) return true;
  return card.colors.includes(code);
}

/** Matches a builder type filter label ("All", "Creature", etc.) against main card types (before "—"). */
export function matchesBuilderTypeFilter(
  card: Pick<BuilderCard, "type"> | undefined,
  typeLabel: string,
): boolean {
  if (typeLabel === "All") return true;
  if (!card) return false;
  const mainTypes = (card.type.split(/[—-]/)[0] ?? "")
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
  return mainTypes.includes(typeLabel.toLowerCase());
}
