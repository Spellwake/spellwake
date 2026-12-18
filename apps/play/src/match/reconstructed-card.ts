/**
 * Reactive battlefield card face reconstruction.
 *
 * 95%+ of permanents render their untouched Scryfall printing scan. Whenever
 * the rules engine's live `publicProperties` fundamentally alter a permanent's
 * identity or characteristics (land subtypes, card types, supertypes, creature
 * subtypes, colors, removed abilities, or statically granted keywords — never
 * counters or P/T-only adjustments), this module reconstructs an authentic
 * Magic card face via `@spellwake/card-renderer` using the printing's original
 * artwork crop, set symbol, rarity, and collector metadata.
 */

import { useEffect, useMemo, useRef, useState } from "react";
import type { PlayerObject } from "@spellwake/application-contracts";
import {
  renderCardFrameToCanvas,
  type CardFaceFrameInput,
  type CardFrameAccent,
  type CardFrameBorder,
  type CardFrameEffect,
  type CardRarityKind,
} from "@spellwake/card-renderer";
import { toArtCropUrl } from "../data/scryfall-images";
import {
  tokenReconstructionFallbackPrint,
  visiblePrint,
  type MatchPrint,
  type MatchPrints,
} from "./match-prints";

type PlayerPublicProperties = NonNullable<PlayerObject["publicProperties"]>;

const WUBRG_ORDER = ["W", "U", "B", "R", "G"] as const;
type WubrgColor = (typeof WUBRG_ORDER)[number];

const WIRE_TO_WUBRG: Readonly<Record<string, WubrgColor>> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
};

const BASIC_LAND_MANA: Readonly<Record<string, string>> = {
  Plains: "{W}",
  Island: "{U}",
  Swamp: "{B}",
  Mountain: "{R}",
  Forest: "{G}",
};

const BASIC_LAND_ORDER = ["Plains", "Island", "Swamp", "Mountain", "Forest"] as const;

const SUPERTYPE_ORDER = ["basic", "legendary", "snow", "world", "ongoing"] as const;
const SUPERTYPE_LABEL: Readonly<Record<string, string>> = {
  basic: "Basic",
  legendary: "Legendary",
  snow: "Snow",
  world: "World",
  ongoing: "Ongoing",
};

const CARD_TYPE_ORDER = [
  "kindred",
  "tribal",
  "artifact",
  "enchantment",
  "land",
  "creature",
  "planeswalker",
  "battle",
  "instant",
  "sorcery",
] as const;

const CARD_TYPE_LABEL: Readonly<Record<string, string>> = {
  kindred: "Kindred",
  tribal: "Tribal",
  artifact: "Artifact",
  enchantment: "Enchantment",
  land: "Land",
  creature: "Creature",
  planeswalker: "Planeswalker",
  battle: "Battle",
  instant: "Instant",
  sorcery: "Sorcery",
};

const KNOWN_SUPERTYPES = new Set<string>(Object.keys(SUPERTYPE_LABEL));
const KNOWN_CARD_TYPES = new Set<string>(Object.keys(CARD_TYPE_LABEL));

/** Canonical display labels for wire land subtypes whose enum spelling differs from MTG type lines. */
const LAND_SUBTYPE_CANONICAL: Readonly<Record<string, string>> = {
  plains: "Plains",
  island: "Island",
  swamp: "Swamp",
  mountain: "Mountain",
  forest: "Forest",
  cave: "Cave",
  desert: "Desert",
  gate: "Gate",
  lair: "Lair",
  locus: "Locus",
  mine: "Mine",
  planet: "Planet",
  "power-plant": "Power-Plant",
  powerplant: "Power-Plant",
  sphere: "Sphere",
  tower: "Tower",
  town: "Town",
  "urza's": "Urza's",
  urzas: "Urza's",
};

function formatLandSubtype(raw: string): string {
  return LAND_SUBTYPE_CANONICAL[raw.trim().toLowerCase()] ?? raw;
}

function normalizeLandSubtypeKey(raw: string): string {
  return formatLandSubtype(raw).toLowerCase();
}

function isKnownLandSubtype(raw: string): boolean {
  return Object.prototype.hasOwnProperty.call(
    LAND_SUBTYPE_CANONICAL,
    raw.trim().toLowerCase(),
  );
}

const KNOWN_BATTLE_SUBTYPES = new Set<string>(["Siege"]);

const CHANGELING_SUBTYPE_THRESHOLD = 25;

const KNOWN_ENCHANTMENT_SUBTYPES = new Set<string>([
  "Aura",
  "Background",
  "Cartouche",
  "Case",
  "Class",
  "Curse",
  "Plan",
  "Role",
  "Room",
  "Rune",
  "Saga",
  "Shard",
  "Shrine",
]);

const KNOWN_ARTIFACT_SUBTYPES = new Set<string>([
  "Attraction",
  "Blood",
  "Bobblehead",
  "Book",
  "Clue",
  "Communicator",
  "Contraption",
  "Equipment",
  "Food",
  "Fortification",
  "Gold",
  "Heartwood",
  "Incubator",
  "Infinity",
  "Junk",
  "Lander",
  "Map",
  "Mutagen",
  "Powerstone",
  "Shard",
  "Spacecraft",
  "Stone",
  "Treasure",
  "Vehicle",
  "Vibranium",
]);

const KNOWN_SPELL_SUBTYPES = new Set<string>([
  "Adventure",
  "Arcane",
  "Lesson",
  "Omen",
  "Trap",
]);

/** Non-battlefield or engine-internal keywords that should never trigger card reconstruction. */
const IGNORED_KEYWORDS = new Set<string>([
  "partner",
  "choose-a-background",
  "doctors-companion",
  "bargain",
  "convoke",
  "improvise",
  "retrace",
  "jump-start",
  "rebound",
  "delve",
  "split-second",
  "devoid",
  "start-your-engines",
  "daybound",
  "nightbound",
  "power-up",
  "cascade",
  "storm",
  "dredge",
  "madness",
  "miracle",
  "foretell",
  "plot",
  "suspend",
  "escape",
  "flashback",
  "disturb",
  "aftermath",
  "cycling",
  "kicker",
  "buyback",
  "overload",
  "spectacle",
  "blitz",
  "dash",
  "evoke",
  "mutate",
  "bestow",
  "ninjutsu",
  "prototype",
  "warp",
  "mayhem",
  "harmonize",
  "offspring",
  "encore",
  "unearth",
  "embalm",
  "eternalize",
  "squad",
  "spree",
  "impending",
  // Engine summary/synthetic keywords whose exact printed phrasing isn't 1:1 with the wire token.
  "protection-from-creature-subtype",
  "any-protection",
  "any-landwalk",
  "hexproof-from",
]);

const SPECIAL_KEYWORD_LABELS: Readonly<Record<string, string>> = {
  "first-strike": "First strike",
  "double-strike": "Double strike",
  "damage-cannot-be-prevented": "Damage can't be prevented",
  "protection-from-white": "Protection from white",
  "protection-from-blue": "Protection from blue",
  "protection-from-black": "Protection from black",
  "protection-from-red": "Protection from red",
  "protection-from-green": "Protection from green",
  "protection-from-multicolored": "Protection from multicolored",
  "nonbasic-landwalk": "Nonbasic landwalk",
  "legendary-landwalk": "Legendary landwalk",
  "snow-landwalk": "Snow landwalk",
  "snow-forestwalk": "Snow forestwalk",
  "snow-swampwalk": "Snow swampwalk",
  "artifact-landwalk": "Artifact landwalk",
  "bands-with-other-legendary-creatures": "Bands with other legendary creatures",
  "bands-with-other-creatures-named-wolves-of-the-hunt":
    "Bands with other creatures named Wolves of the Hunt",
};

function formatKeywordLabel(keyword: string): string {
  const mapped = SPECIAL_KEYWORD_LABELS[keyword];
  if (mapped) return mapped;
  const spaced = keyword.replaceAll("-", " ");
  return spaced.charAt(0).toUpperCase() + spaced.slice(1);
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function normalizeSubtypeToken(token: string): string {
  return token.trim().toLowerCase();
}

interface ParsedTypeLine {
  isToken: boolean;
  supertypes: Set<string>;
  cardTypes: Set<string>;
  subtypes: string[];
  subtypeSet: Set<string>;
}

/** Parse a single face's MTG type line into supertypes, card types, and subtypes. */
export function parsePrintedTypeLine(rawTypeLine: string): ParsedTypeLine {
  // Handle single-face text or front face if a combined `//` string slipped in.
  const facePart = (rawTypeLine.split(/\s*\/\/\s*/)[0] ?? rawTypeLine).trim();
  const [leftRaw, rightRaw] = facePart.split(/\s*[—–-]\s*(.+)/);
  const leftTokens = (leftRaw ?? "").trim().split(/\s+/).filter(Boolean);

  let isToken = false;
  const supertypes = new Set<string>();
  const cardTypes = new Set<string>();

  for (const token of leftTokens) {
    const lower = token.toLowerCase();
    if (lower === "token") {
      isToken = true;
    } else if (KNOWN_SUPERTYPES.has(lower)) {
      supertypes.add(lower);
    } else if (lower === "tribal") {
      // Engine always projects canonical "kindred" for legacy Tribal cards.
      cardTypes.add("kindred");
    } else if (KNOWN_CARD_TYPES.has(lower)) {
      cardTypes.add(lower);
    }
  }

  const subtypes: string[] = [];
  const subtypeSet = new Set<string>();
  if (rightRaw) {
    // Handle multi-word subtypes like "Time Lord" or "Power-Plant" cleanly while
    // keeping standard space-delimited MTG subtypes.
    const rawTokens = rightRaw.trim().split(/\s+/).filter(Boolean);
    for (let i = 0; i < rawTokens.length; i += 1) {
      const tok = rawTokens[i]!;
      const next = rawTokens[i + 1];
      if (tok === "Time" && next === "Lord") {
        subtypes.push("Time Lord");
        subtypeSet.add("time lord");
        i += 1;
        continue;
      }
      if (tok === "Assembly" && next === "Worker") {
        subtypes.push("Assembly-Worker");
        subtypeSet.add("assembly-worker");
        i += 1;
        continue;
      }
      subtypes.push(tok);
      subtypeSet.add(normalizeSubtypeToken(tok));
    }
  }

  return { isToken, supertypes, cardTypes, subtypes, subtypeSet };
}

function setsEqual(a: ReadonlySet<string>, b: ReadonlySet<string>): boolean {
  if (a.size !== b.size) return false;
  for (const value of a) {
    if (!b.has(value)) return false;
  }
  return true;
}

function extractManaCostColors(manaCost: string | null | undefined): WubrgColor[] {
  if (!manaCost) return [];
  const found = new Set<WubrgColor>();
  const regex = /\{([^}]+)\}/g;
  let match: RegExpExecArray | null;
  while ((match = regex.exec(manaCost)) !== null) {
    const token = (match[1] ?? "").trim().toUpperCase();
    for (const part of token.split("/")) {
      if (part === "W" || part === "U" || part === "B" || part === "R" || part === "G") {
        found.add(part);
      }
    }
  }
  return WUBRG_ORDER.filter((c) => found.has(c));
}

function liveWubrgColors(props: PlayerPublicProperties): WubrgColor[] {
  const found = new Set<WubrgColor>();
  for (const color of props.colors) {
    const wubrg = WIRE_TO_WUBRG[color];
    if (wubrg) found.add(wubrg);
  }
  return WUBRG_ORDER.filter((c) => found.has(c));
}

function hasPrintedKeyword(rulesText: string, keyword: string): boolean {
  if (!rulesText.trim()) return false;

  if (keyword === "damage-cannot-be-prevented") {
    return /\bcan(?:not|'t)\s+be\s+prevented\b/i.test(rulesText);
  }

  // Protection from <color> in Oracle text often groups colors ("protection from white and from black",
  // "protection from red, white, and blue") or uses universal phrasing ("from all colors", "from everything").
  if (keyword.startsWith("protection-from-")) {
    const quality = keyword.slice("protection-from-".length).replaceAll("-", " ");
    if (
      /\bprotection from (?:all colors|everything|each color)\b/i.test(rulesText) ||
      new RegExp(`\\bprotection from\\b[^.\\n]*\\b${escapeRegExp(quality)}\\b`, "i").test(rulesText)
    ) {
      return true;
    }
  }

  // Engine aliases (`values.rs`) map specialty keywords onto standard wire tokens.
  if (keyword.startsWith("bands-with-other-")) {
    const label = formatKeywordLabel(keyword);
    return new RegExp(`\\b${escapeRegExp(label)}\\b`, "i").test(rulesText);
  }
  if (
    keyword === "menace" &&
    (/\bdaunt\b/i.test(rulesText) ||
      /\bcan't be blocked by creatures with power 2 or less\b/i.test(rulesText))
  ) {
    return true;
  }
  if (keyword === "indestructible" && /\bhope\b/i.test(rulesText)) {
    return true;
  }
  if (keyword === "lifelink" && /\b(?:squirrel|knight)lifelink\b/i.test(rulesText)) {
    return true;
  }
  if (keyword === "first-strike" && /\blast strike\b/i.test(rulesText)) {
    return true;
  }

  // Strip target/token reference clauses ("target creature with flying",
  // "1/1 Bird creature token with flying", "creatures without flying") so
  // referencing another permanent's keyword doesn't mask a newly granted keyword.
  const cleanedText = rulesText.replace(/\b(?:with|without)\s+[^.\n;)]+/gi, " ");
  const label = formatKeywordLabel(keyword);
  const pattern = new RegExp(`\\b${escapeRegExp(label)}\\b`, "i");
  return pattern.test(cleanedText);
}

function hasKeywordCounter(object: PlayerObject, keyword: string): boolean {
  const spaced = keyword.replaceAll("-", " ").toLowerCase();
  return object.counters.some(
    (c) => c.count !== "0" && c.name.trim().toLowerCase() === spaced,
  );
}

/** Determine whether live colors differ from the card's printed colors without false positives. */
function colorsChanged(
  manaCost: string | null | undefined,
  rulesText: string,
  parsedType: ParsedTypeLine,
  liveColors: readonly WubrgColor[],
  isTransformedBack: boolean,
): boolean {
  // Transformed back faces and zero-mana nonland cards (Pacts, Kobolds, Dryad Arbor)
  // rely on a printed color indicator that isn't separately carried on `PlayerCharacteristics`.
  const trimmedCost = manaCost?.trim() ?? "";
  const hasManaCost = trimmedCost.length > 0;
  if (!hasManaCost) {
    if (isTransformedBack) return false;
    // Pure non-creature lands have no printed color indicator (only Dryad Arbor is a colored Land Creature).
    if (parsedType.cardTypes.has("land") && !parsedType.cardTypes.has("creature")) {
      return liveColors.length > 0;
    }
    return false;
  }

  // `{0}` non-artifact, non-land cards (Rograkh, Kobolds of Kher Keep, Crimson Kobolds)
  // carry a printed color indicator not represented in their `{0}` mana cost.
  if (
    trimmedCost === "{0}" &&
    !parsedType.cardTypes.has("artifact") &&
    !parsedType.cardTypes.has("land")
  ) {
    return false;
  }

  // Devoid cards are printed colorless regardless of colored mana cost.
  if (/\bdevoid\b/i.test(rulesText)) {
    return liveColors.length > 0;
  }

  // Characteristic-defining color text (e.g., "is all colors", "is green and white").
  if (/\bis (?:all colors|colorless|white|blue|black|red|green)\b/i.test(rulesText)) {
    return false;
  }

  const printedColors = extractManaCostColors(manaCost);
  if (printedColors.length !== liveColors.length) return true;
  return printedColors.some((c, i) => c !== liveColors[i]);
}

function formatIntrinsicLandManaSentence(basicLandTypes: readonly string[]): string {
  const ordered = BASIC_LAND_ORDER.filter((t) => basicLandTypes.includes(t));
  const pips = ordered.map((t) => BASIC_LAND_MANA[t]).filter((p): p is string => Boolean(p));
  if (pips.length === 0) return "";
  if (pips.length === 1) return `({T}: Add ${pips[0]}.)`;
  if (pips.length === 2) return `({T}: Add ${pips[0]} or ${pips[1]}.)`;
  const head = pips.slice(0, -1).join(", ");
  const last = pips[pips.length - 1];
  return `({T}: Add ${head}, or ${last}.)`;
}

function buildEffectiveTypeLine(
  parsed: ParsedTypeLine,
  props: PlayerPublicProperties,
  printedCreatureSubtypes: readonly string[],
  hasAllCreatureTypes: boolean,
): string {
  const leftParts: string[] = [];
  if (parsed.isToken) leftParts.push("Token");

  const liveSupertypes = new Set<string>(props.supertypes);
  for (const st of SUPERTYPE_ORDER) {
    if (liveSupertypes.has(st)) leftParts.push(SUPERTYPE_LABEL[st]!);
  }

  const liveCardTypes = new Set<string>(props.cardTypes);
  for (const ct of CARD_TYPE_ORDER) {
    if (liveCardTypes.has(ct)) leftParts.push(CARD_TYPE_LABEL[ct]!);
  }

  const subtypes: string[] = [];
  const seen = new Set<string>();
  const pushUnique = (label: string) => {
    const key = normalizeSubtypeToken(label);
    if (!key || seen.has(key)) return;
    seen.add(key);
    subtypes.push(label);
  };

  // Live artifact subtypes (projected from engine `current_artifact_subtypes`).
  // For pre-update archived replay snapshots where `props.artifactTypes` is undefined,
  // preserve printed artifact subtypes so historical replays never lose Equipment/Vehicle/Treasure.
  if (liveCardTypes.has("artifact")) {
    if (props.artifactTypes !== undefined) {
      for (const sub of props.artifactTypes) pushUnique(sub);
    } else {
      for (const sub of parsed.subtypes) {
        if (KNOWN_ARTIFACT_SUBTYPES.has(sub)) pushUnique(sub);
      }
    }
  }

  // Live enchantment subtypes
  if (liveCardTypes.has("enchantment")) {
    for (const sub of props.enchantmentTypes ?? []) pushUnique(sub);
  }

  // Live land subtypes — basic land subtypes in canonical WUBRG order first, then formatted nonbasic land subtypes.
  if (liveCardTypes.has("land")) {
    const formattedLandTypes = props.landTypes.map(formatLandSubtype);
    for (const basic of BASIC_LAND_ORDER) {
      if (formattedLandTypes.includes(basic)) pushUnique(basic);
    }
    for (const sub of formattedLandTypes) pushUnique(sub);
  }

  // Live creature subtypes — never dump 290+ vocabulary entries onto a single type line
  // for Changeling / Maskwood Nexus / Mistform Ultimus; keep printed subtypes instead.
  if (liveCardTypes.has("creature") || liveCardTypes.has("kindred") || liveCardTypes.has("tribal")) {
    if (hasAllCreatureTypes) {
      if (printedCreatureSubtypes.length > 0) {
        for (const sub of printedCreatureSubtypes) pushUnique(sub);
      } else if (props.keywords.includes("changeling")) {
        pushUnique("Shapeshifter");
      }
    } else {
      for (const sub of props.creatureTypes) pushUnique(sub);
    }
  }

  // Live planeswalker subtypes
  if (liveCardTypes.has("planeswalker")) {
    for (const sub of props.planeswalkerTypes ?? []) pushUnique(sub);
  }

  // Preserve printed battle subtypes (e.g. Siege) while still a Battle.
  if (liveCardTypes.has("battle")) {
    for (const sub of parsed.subtypes) {
      if (KNOWN_BATTLE_SUBTYPES.has(sub)) pushUnique(sub);
    }
  }

  // Live spell subtypes
  if (liveCardTypes.has("instant") || liveCardTypes.has("sorcery")) {
    for (const sub of props.spellTypes ?? []) pushUnique(sub);
  }

  const left = leftParts.join(" ");
  return subtypes.length > 0 ? `${left} — ${subtypes.join(" ")}` : left;
}

function normalizeRarity(raw: string | null | undefined): CardRarityKind {
  switch ((raw ?? "").trim().toLowerCase()) {
    case "uncommon":
      return "uncommon";
    case "rare":
      return "rare";
    case "mythic":
    case "special":
    case "bonus":
      return "mythic";
    default:
      return "common";
  }
}

function normalizeBorder(raw: string | null | undefined): CardFrameBorder {
  switch ((raw ?? "").trim().toLowerCase()) {
    case "white":
      return "white";
    case "silver":
      return "silver";
    case "gold":
      return "gold";
    default:
      return "black";
  }
}

const VALID_FRAME_EFFECTS = new Set<string>([
  "snow",
  "miracle",
  "devoid",
  "companion",
  "lesson",
  "tombstone",
  "universesbeyond",
  "nyxtouched",
  "enchantment",
]);

function resolveFrameAccent(
  liveCardTypes: ReadonlySet<string>,
  liveColors: readonly WubrgColor[],
  manaCost: string | null | undefined,
): CardFrameAccent {
  // Lands use `@spellwake/card-renderer`'s built-in `detectLandColors` (mono land,
  // canonical guild dual-land split pinline, or 3-5 color gold land pinline).
  if (liveCardTypes.has("land") && !liveCardTypes.has("creature")) {
    return "auto";
  }
  if (liveCardTypes.has("land") && liveCardTypes.has("creature")) {
    return "auto";
  }
  const manaColors = extractManaCostColors(manaCost);
  const colorsMatchMana =
    manaColors.length === liveColors.length &&
    manaColors.every((c, i) => c === liveColors[i]);
  if (colorsMatchMana) {
    if (liveColors.length === 0) {
      return liveCardTypes.has("artifact") ? "artifact" : "colorless";
    }
    return "auto";
  }
  if (liveColors.length === 0) {
    return liveCardTypes.has("artifact") ? "artifact" : "colorless";
  }
  if (liveColors.length === 1 && liveColors[0]) {
    return liveColors[0];
  }
  return "gold";
}

function resolveBackArtCropUrl(print: MatchPrint): string | null {
  // Custom cards deliberately leave `artCropUrl: null` because `backUrl` is a full-card
  // render rather than a Scryfall artwork crop; never nest a full card inside the art box.
  if (!print.artCropUrl) return null;
  const converted = toArtCropUrl(print.backUrl);
  if (converted && converted.includes("/art_crop/")) return converted;
  return print.artCropUrl;
}

/**
 * Strip selectively removed keywords (e.g. Archetype of Imagination removing
 * Flying, Shadowspear removing Hexproof/Indestructible) from printed keyword
 * lines. Any removed keyword not cleanly matched on a keyword line is returned
 * in `remaining` so we can append an explicit `(Loses ...)` reminder.
 */
function stripRemovedKeywordsFromText(
  baseText: string,
  removedKeywords: readonly string[],
): { text: string; remaining: string[] } {
  if (!baseText.trim() || removedKeywords.length === 0) {
    return { text: baseText, remaining: [...removedKeywords] };
  }
  const strippedSet = new Set<string>();
  const lines = baseText.split("\n");
  const nextLines: string[] = [];

  for (const rawLine of lines) {
    const trimmed = rawLine.trim();
    if (!trimmed) continue;

    // Only rewrite pure keyword lines (optional parenthetical reminder per keyword,
    // comma- or semicolon-separated, no period outside parentheses — avoids mangling prose abilities).
    const withoutParens = trimmed.replace(/\s*\([^)]*\)/g, "").trim();
    const isKeywordListLine =
      withoutParens.length > 0 &&
      !/[.!?:"—]/.test(withoutParens) &&
      withoutParens.split(/[,;]/).every((part) => part.trim().split(/\s+/).length <= 8);

    if (!isKeywordListLine) {
      nextLines.push(rawLine);
      continue;
    }

    // Split on top-level commas or semicolons (outside parentheses), preserving separators.
    const segments: { text: string; sepAfter: string }[] = [];
    let depth = 0;
    let start = 0;
    for (let i = 0; i < trimmed.length; i += 1) {
      const ch = trimmed[i];
      if (ch === "(") depth += 1;
      else if (ch === ")" && depth > 0) depth -= 1;
      else if ((ch === "," || ch === ";") && depth === 0) {
        segments.push({ text: trimmed.slice(start, i).trim(), sepAfter: ch });
        start = i + 1;
      }
    }
    segments.push({ text: trimmed.slice(start).trim(), sepAfter: "" });

    const kept: { text: string; sepAfter: string }[] = [];
    for (const seg of segments) {
      if (!seg.text) continue;
      const segHead = seg.text.replace(/\s*\([^)]*\)\s*$/, "").trim();
      const matchedKw = removedKeywords.find(
        (kw) => segHead.toLowerCase() === formatKeywordLabel(kw).toLowerCase(),
      );
      if (matchedKw) {
        strippedSet.add(matchedKw);
      } else {
        kept.push(seg);
      }
    }

    if (kept.length > 0) {
      const joined = kept
        .map((seg, idx) => (idx < kept.length - 1 ? `${seg.text}${seg.sepAfter || ","} ` : seg.text))
        .join("");
      const capitalized = joined.charAt(0).toUpperCase() + joined.slice(1);
      nextLines.push(capitalized);
    }
  }

  const remaining = removedKeywords.filter((kw) => !strippedSet.has(kw));
  return { text: nextLines.join("\n"), remaining };
}
function extractSurvivingManaLines(
  object: PlayerObject,
  coveredBasicLands: readonly string[],
): string[] {
  const coveredPips = new Set<string>(
    coveredBasicLands
      .map((land) => BASIC_LAND_MANA[land])
      .filter((pip): pip is string => Boolean(pip)),
  );
  const out: string[] = [];
  const seen = new Set<string>();
  for (const ability of object.abilities) {
    if (ability.kind !== "mana") continue;
    const raw = (ability.oracleText ?? ability.label).trim();
    if (!raw) continue;
    // Skip redundant single-pip basic land tap lines already covered by the intrinsic basic land reminder.
    const basicTapMatch = /^\(?\{T\}:\s*Add\s*(\{[WUBRG]\})\.?\)?$/i.exec(raw);
    if (basicTapMatch && basicTapMatch[1] && coveredPips.has(basicTapMatch[1].toUpperCase())) {
      continue;
    }
    const key = raw.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(raw);
    }
  }
  return out;
}

export interface ReconstructedCardDescriptor {
  /** Deterministic cache key shared across identical reconstructed permanents. */
  signature: string;
  /** Live P/T baked directly into the reconstructed card's P/T box (if any). */
  bakedPower: string | null;
  bakedToughness: string | null;
  /** Full 300-DPI card-frame render input for `@spellwake/card-renderer`. */
  input: CardFaceFrameInput;
}

/**
 * Inspect a battlefield permanent and return a `ReconstructedCardDescriptor`
 * ONLY if its live engine characteristics fundamentally differ from its printed
 * card face. Returns `null` for unchanged cards (and for counters / P/T-only
 * buffs or damage), keeping the untouched Scryfall printing on the table.
 */
export function describeReconstructedCard(
  object: PlayerObject,
  print: MatchPrint | undefined,
  options?: { artist?: string | null },
): ReconstructedCardDescriptor | null {
  if (object.faceDown || object.identity.kind !== "known" || !object.publicProperties) {
    return null;
  }
  const props = object.publicProperties;
  const printed = object.identity.characteristics;

  // Never reconstruct non-permanent special card layouts (planes, schemes, emblems, tokens without art).
  if (/^(?:Plane|Phenomenon|Ongoing Scheme|Scheme|Emblem|Conspiracy|Dungeon)\b/i.test(printed.typeLine)) {
    return null;
  }

  // Must have a real Scryfall art crop to faithfully reconstruct the printing.
  // For color-changed tokens (e.g. a white Soldier token turned into a 3/3 green Elk),
  // fall back to the color-agnostic token art crop so reconstruction preserves artwork.
  const effectivePrint = print ?? tokenReconstructionFallbackPrint(object);
  const isTransformedBack = Boolean(object.transformFace?.backFaceUp);
  const artUrl = effectivePrint
    ? isTransformedBack
      ? resolveBackArtCropUrl(effectivePrint)
      : effectivePrint.artCropUrl
    : null;
  if (!artUrl) return null;

  // Skip landscape Battle frames and split Room frames while they retain their special layout
  // (reconstructing a Battle that became a non-Battle like an Oko Elk is still supported!).
  if (
    props.cardTypes.includes("battle") ||
    (effectivePrint?.layout === "split" &&
      props.cardTypes.includes("enchantment") &&
      props.abilitiesRemoved !== true)
  ) {
    return null;
  }

  const parsed = parsePrintedTypeLine(printed.typeLine);

  // 1. Compare supertypes
  const liveSupertypes = new Set<string>(props.supertypes);
  const supertypesChanged = !setsEqual(parsed.supertypes, liveSupertypes);

  // 2. Compare card types
  const liveCardTypes = new Set<string>(props.cardTypes);
  const cardTypesChanged = !setsEqual(parsed.cardTypes, liveCardTypes);

  // 3. Compare land subtypes (normalizing wire names like Urzas/PowerPlant <-> Urza's/Power-Plant)
  const printedLandTypes = new Set<string>(
    parsed.subtypes.filter(isKnownLandSubtype).map(normalizeLandSubtypeKey),
  );
  const liveLandTypes = new Set<string>(props.landTypes.map(normalizeLandSubtypeKey));
  const landTypesChanged = !setsEqual(printedLandTypes, liveLandTypes);

  // 3b. Compare artifact subtypes (live `current_artifact_subtypes` — Swift Reconfiguration, Bludgeon Brawl, etc.)
  // When `props.artifactTypes` is undefined (e.g. archived pre-update replay snapshots), skip
  // false-positive subtype diffs for unchanged Artifacts while still catching gained subtypes.
  const printedArtifactTypes = parsed.cardTypes.has("artifact")
    ? new Set<string>(
        parsed.subtypes.filter((s) => KNOWN_ARTIFACT_SUBTYPES.has(s)).map(normalizeSubtypeToken),
      )
    : new Set<string>();
  const liveArtifactTypes = new Set<string>(
    (props.artifactTypes ?? []).map(normalizeSubtypeToken),
  );
  const artifactTypesChanged =
    props.artifactTypes !== undefined && !setsEqual(printedArtifactTypes, liveArtifactTypes);

  // 4. Compare enchantment subtypes (avoid double-counting `Shard` when the engine routes
  // `Artifact Enchantment — Shard` into `artifactTypes` only).
  const printedEnchTypes = parsed.cardTypes.has("enchantment")
    ? new Set<string>(
        parsed.subtypes
          .filter(
            (s) =>
              KNOWN_ENCHANTMENT_SUBTYPES.has(s) &&
              !(s === "Shard" && printedArtifactTypes.has("shard")),
          )
          .map(normalizeSubtypeToken),
      )
    : new Set<string>();
  const liveEnchTypes = new Set<string>((props.enchantmentTypes ?? []).map(normalizeSubtypeToken));
  const enchTypesChanged = !setsEqual(printedEnchTypes, liveEnchTypes);

  // 5. Compare planeswalker subtypes (when planeswalker)
  const livePwTypes = new Set<string>((props.planeswalkerTypes ?? []).map(normalizeSubtypeToken));
  const printedNonCreatureKnown = new Set<string>([
    ...parsed.subtypes.filter(isKnownLandSubtype).map(normalizeSubtypeToken),
    ...printedLandTypes,
    ...printedArtifactTypes,
    ...printedEnchTypes,
    ...parsed.subtypes.filter((s) => KNOWN_SPELL_SUBTYPES.has(s)).map(normalizeSubtypeToken),
    ...parsed.subtypes.filter((s) => KNOWN_BATTLE_SUBTYPES.has(s)).map(normalizeSubtypeToken),
  ]);
  const printedPwTypes = parsed.cardTypes.has("planeswalker")
    ? new Set<string>(
        parsed.subtypes
          .map(normalizeSubtypeToken)
          .filter((s) => !printedNonCreatureKnown.has(s)),
      )
    : new Set<string>();
  const pwTypesChanged =
    (parsed.cardTypes.has("planeswalker") || liveCardTypes.has("planeswalker")) &&
    !setsEqual(printedPwTypes, livePwTypes);

  // 6. Compare creature subtypes (handling Changeling / all-creature-types vocabulary expansion cleanly)
  const printedCreatureSubtypes =
    parsed.cardTypes.has("creature") || parsed.cardTypes.has("kindred")
      ? parsed.subtypes.filter((s) => {
          const norm = normalizeSubtypeToken(s);
          return !printedNonCreatureKnown.has(norm) && !printedPwTypes.has(norm);
        })
      : [];
  const printedCreatureTypes = new Set<string>(printedCreatureSubtypes.map(normalizeSubtypeToken));
  const liveCreatureTypes = new Set<string>(props.creatureTypes.map(normalizeSubtypeToken));
  const printedHasChangeling = hasPrintedKeyword(printed.rulesText, "changeling");
  const liveHasChangeling = props.keywords.includes("changeling");
  const hasAllCreatureTypes =
    liveHasChangeling || props.creatureTypes.length >= CHANGELING_SUBTYPE_THRESHOLD;
  const creatureTypesChanged =
    printedHasChangeling && liveHasChangeling
      ? false
      : !setsEqual(printedCreatureTypes, liveCreatureTypes);

  // 7. Compare colors
  const liveColors = liveWubrgColors(props);
  const hasColorChange = colorsChanged(
    printed.manaCost,
    printed.rulesText,
    parsed,
    liveColors,
    isTransformedBack,
  );

  // 8. Check abilities removed (Blood Moon / Harbinger / Humility / Dress Down / Oko / Darksteel Mutation)
  const abilitiesRemoved = props.abilitiesRemoved === true;

  // 9. Check statically granted keywords.
  // - Tokens project empty `rulesText` with their printed keywords in `props.keywords`, so
  //   keywords alone don't trigger reconstruction on unchanged tokens. However, once a token
  //   IS reconstructed for another change (e.g. Cyberdrive Awakener animating a Treasure with
  //   Flying, or Painter's Servant changing a Spirit's color), we DO render its live keywords
  //   and surviving abilities so its text box isn't erased.
  // - When `abilitiesRemoved` is true (e.g. Darksteel Mutation granting Indestructible to a card
  //   that originally had Indestructible), keep ALL surviving/re-granted live keywords!
  const isEmptyTextToken =
    (parsed.isToken || !object.identity.printingId) && printed.rulesText.trim().length === 0;
  const liveDisplayKeywords = props.keywords
    .filter(
      (kw) =>
        !IGNORED_KEYWORDS.has(kw) &&
        !hasKeywordCounter(object, kw) &&
        (abilitiesRemoved || isEmptyTextToken || !hasPrintedKeyword(printed.rulesText, kw)),
    )
    .map(formatKeywordLabel);
  const grantedKeywordsTrigger = !isEmptyTextToken && liveDisplayKeywords.length > 0;

  // 10. Check selectively removed printed keywords (Archetype of Imagination, Shadowspear, AllKeywords)
  const removedKeywords = abilitiesRemoved
    ? []
    : (props.removedKeywords ?? []).filter((kw) => !IGNORED_KEYWORDS.has(kw));

  const changed =
    supertypesChanged ||
    cardTypesChanged ||
    landTypesChanged ||
    artifactTypesChanged ||
    enchTypesChanged ||
    pwTypesChanged ||
    creatureTypesChanged ||
    hasColorChange ||
    abilitiesRemoved ||
    grantedKeywordsTrigger ||
    removedKeywords.length > 0;

  if (!changed) return null;

  // Reconstruct live type line, rules text, frame accent, and P/T box.
  const effectiveTypeLine = buildEffectiveTypeLine(
    parsed,
    props,
    printedCreatureSubtypes,
    hasAllCreatureTypes,
  );
  const formattedLiveLandTypes = props.landTypes.map(formatLandSubtype);
  const liveBasicLands = BASIC_LAND_ORDER.filter((t) => formattedLiveLandTypes.includes(t));
  const addedBasicLands = liveBasicLands.filter(
    (t) => !printedLandTypes.has(normalizeLandSubtypeKey(t)),
  );

  const rulesParagraphs: string[] = [];
  if (abilitiesRemoved) {
    // Printed abilities were stripped (CR 305.7, Layer 6 AbilityRemoval::All/NonMana, etc.).
    // Show surviving intrinsic basic land mana, any surviving/granted mana abilities
    // (Imprisoned in the Moon, Alpine Moon, NonMana removal), and any re-granted keywords
    // (e.g. Darksteel Mutation's Indestructible).
    if (liveCardTypes.has("land") && liveBasicLands.length > 0) {
      const manaLine = formatIntrinsicLandManaSentence(liveBasicLands);
      if (manaLine) rulesParagraphs.push(manaLine);
    }
    const survivingMana = extractSurvivingManaLines(
      object,
      liveCardTypes.has("land") ? liveBasicLands : [],
    );
    for (const line of survivingMana) rulesParagraphs.push(line);
    if (liveDisplayKeywords.length > 0) {
      rulesParagraphs.push(liveDisplayKeywords.join(", "));
    }
  } else {
    const rawBaseText = printed.rulesText.trim();
    const stripped =
      removedKeywords.length > 0
        ? stripRemovedKeywordsFromText(rawBaseText, removedKeywords)
        : { text: rawBaseText, remaining: [] };
    const baseText = stripped.text.trim();
    const isPureBasicReminder = /^\(\{T\}: Add [^)]+\.\)$/.test(baseText);
    if (liveCardTypes.has("land") && liveBasicLands.length > 0 && (!baseText || isPureBasicReminder)) {
      const manaLine = formatIntrinsicLandManaSentence(liveBasicLands);
      if (manaLine) rulesParagraphs.push(manaLine);
    } else {
      if (baseText) rulesParagraphs.push(baseText);
      if (liveCardTypes.has("land") && addedBasicLands.length > 0) {
        const manaLine = formatIntrinsicLandManaSentence(addedBasicLands);
        if (manaLine) rulesParagraphs.push(manaLine);
      }
    }
    if (isEmptyTextToken) {
      // Tokens carry empty `printed.rulesText`, so when modified without removing abilities
      // (e.g. Cyberdrive Awakener animating a Treasure), preserve their live mana/activated abilities.
      const seenTokenLines = new Set<string>(rulesParagraphs.map((l) => l.toLowerCase()));
      for (const ability of object.abilities) {
        const text = (ability.oracleText ?? ability.label).trim();
        if (!text) continue;
        const key = text.toLowerCase();
        if (!seenTokenLines.has(key)) {
          seenTokenLines.add(key);
          rulesParagraphs.push(text);
        }
      }
    }
    if (stripped.remaining.length > 0) {
      const labels = stripped.remaining.map((kw) => formatKeywordLabel(kw).toLowerCase());
      rulesParagraphs.push(`(Loses ${labels.join(", ")}.)`);
    }
    if (hasAllCreatureTypes && !liveHasChangeling && !printedHasChangeling) {
      rulesParagraphs.push("This creature is every creature type.");
    }
    if (liveDisplayKeywords.length > 0) {
      rulesParagraphs.push(liveDisplayKeywords.join(", "));
    }
  }

  const effectiveOracleText = rulesParagraphs.join("\n");

  const isCreatureNow = liveCardTypes.has("creature");
  const wasCreature = parsed.cardTypes.has("creature");
  const hasPrintedPt = Boolean(printed.printedPower && printed.printedToughness);
  const hasStarPrintedPt = Boolean(
    (printed.printedPower && /\*/.test(printed.printedPower)) ||
      (printed.printedToughness && /\*/.test(printed.printedToughness)),
  );
  // Prefer the engine's exact Layer 7b base P/T (`props.basePower`/`baseToughness`) so
  // base-P/T-setting effects (Oko 3/3, Humility 1/1, Nissa 3/3, Darksteel Mutation 0/1,
  // crewed Vehicles) bake their true base P/T into the card frame, NEVER re-rasterize
  // on +1/+1 counters or pump spells, and still display green/red buffed corner badges!
  // Preserve `*/*` printed P/T boxes for CDA creatures when abilities are intact.
  const hasWireBasePt = props.basePower != null && props.baseToughness != null;
  let bakedPower: string | null = null;
  let bakedToughness: string | null = null;
  if (isCreatureNow) {
    if (!abilitiesRemoved && wasCreature && hasStarPrintedPt) {
      bakedPower = printed.printedPower ?? props.basePower ?? props.power;
      bakedToughness = printed.printedToughness ?? props.baseToughness ?? props.toughness;
    } else if (hasWireBasePt) {
      bakedPower = props.basePower!;
      bakedToughness = props.baseToughness!;
    } else {
      const useLivePt = abilitiesRemoved || (!wasCreature && !hasPrintedPt);
      bakedPower = useLivePt ? props.power : printed.printedPower ?? props.power;
      bakedToughness = useLivePt ? props.toughness : printed.printedToughness ?? props.toughness;
    }
  }

  const effectiveLayout: CardFaceFrameInput["layout"] =
    !abilitiesRemoved && liveCardTypes.has("planeswalker")
      ? "planeswalker"
      : !abilitiesRemoved && effectivePrint?.layout === "saga" && liveCardTypes.has("enchantment")
        ? "saga"
        : "normal";

  const frameAccent = resolveFrameAccent(liveCardTypes, liveColors, printed.manaCost);
  const manaColors = extractManaCostColors(printed.manaCost);
  const showColorIndicator =
    liveColors.length > 0 &&
    (liveColors.length !== manaColors.length ||
      liveColors.some((c, i) => c !== manaColors[i]));

  const frameEffects: (CardFrameEffect | "enchantment")[] = [];
  if (liveSupertypes.has("snow")) frameEffects.push("snow");
  if (liveCardTypes.has("enchantment") && liveCardTypes.has("creature")) {
    frameEffects.push("nyxtouched");
  }
  for (const eff of effectivePrint?.frameEffects ?? []) {
    const lower = eff.toLowerCase();
    if (
      VALID_FRAME_EFFECTS.has(lower) &&
      !frameEffects.includes(lower as CardFrameEffect | "enchantment") &&
      (lower !== "snow" || liveSupertypes.has("snow"))
    ) {
      frameEffects.push(lower as CardFrameEffect | "enchantment");
    }
  }
  if (effectivePrint?.isUniversesBeyond && !frameEffects.includes("universesbeyond")) {
    frameEffects.push("universesbeyond");
  }

  const rarity = normalizeRarity(effectivePrint?.rarity);
  const borderColor = normalizeBorder(effectivePrint?.treatment.borderColor);
  const setCode = effectivePrint?.setCode ? effectivePrint.setCode.toUpperCase() : "SWK";
  const language = effectivePrint?.language ? effectivePrint.language.toUpperCase() : "EN";

  const input: CardFaceFrameInput = {
    kind: "card_face",
    layout: effectiveLayout,
    rarity,
    frameAccent,
    frameStyle: "modern",
    borderColor,
    frameEffects: frameEffects.length > 0 ? frameEffects : null,
    securityStamp: effectivePrint?.isUniversesBeyond ? "triangle" : "auto",
    setSymbolUrl: effectivePrint?.setIconUrl ?? null,
    collector: {
      number: effectivePrint?.collectorNumber ?? null,
      setCode,
      language,
    },
    face: {
      name: printed.name,
      manaCost: printed.manaCost ?? null,
      typeLine: effectiveTypeLine,
      oracleText: effectiveOracleText,
      power: bakedPower,
      toughness: bakedToughness,
      loyalty: liveCardTypes.has("planeswalker") ? printed.printedLoyalty ?? null : null,
      defense: liveCardTypes.has("battle") ? printed.printedDefense ?? null : null,
      colorIndicator: showColorIndicator ? liveColors : null,
      artist: options?.artist ?? null,
      artUrl,
    },
  };

  const signature = JSON.stringify([
    effectivePrint?.externalPrintingRef ?? artUrl,
    isTransformedBack ? 1 : 0,
    effectiveLayout,
    rarity,
    borderColor,
    frameAccent,
    frameEffects,
    setCode,
    effectivePrint?.collectorNumber ?? "",
    effectivePrint?.setIconUrl ?? "",
    printed.name,
    printed.manaCost ?? "",
    effectiveTypeLine,
    effectiveOracleText,
    bakedPower ?? "",
    bakedToughness ?? "",
    showColorIndicator ? liveColors : [],
    options?.artist ?? "",
  ]);

  return {
    signature,
    bakedPower,
    bakedToughness,
    input,
  };
}

// ---------------------------------------------------------------------------
// Module-level LRU texture cache + React hook for live matches
// ---------------------------------------------------------------------------

const MAX_RECONSTRUCTED_CACHE = 96;
const reconstructedUrlCache = new Map<string, string>();
const reconstructedPending = new Map<string, Promise<string | null>>();
/** Ref-count of signatures currently mounted on a live battlefield so LRU never revokes visible textures. */
const pinnedSignatureCounts = new Map<string, number>();

function pinSignature(signature: string): void {
  pinnedSignatureCounts.set(signature, (pinnedSignatureCounts.get(signature) ?? 0) + 1);
}

function unpinSignature(signature: string): void {
  const next = (pinnedSignatureCounts.get(signature) ?? 0) - 1;
  if (next <= 0) pinnedSignatureCounts.delete(signature);
  else pinnedSignatureCounts.set(signature, next);
}

function getCachedReconstructedUrl(signature: string): string | null {
  const existing = reconstructedUrlCache.get(signature);
  if (!existing) return null;
  // Refresh LRU recency.
  reconstructedUrlCache.delete(signature);
  reconstructedUrlCache.set(signature, existing);
  return existing;
}

function storeReconstructedUrl(signature: string, url: string): void {
  reconstructedUrlCache.set(signature, url);
  if (reconstructedUrlCache.size <= MAX_RECONSTRUCTED_CACHE) return;
  for (const [oldKey, oldUrl] of reconstructedUrlCache.entries()) {
    if (reconstructedUrlCache.size <= MAX_RECONSTRUCTED_CACHE) break;
    if (oldKey === signature || pinnedSignatureCounts.has(oldKey)) continue;
    reconstructedUrlCache.delete(oldKey);
    URL.revokeObjectURL(oldUrl);
  }
}

async function renderReconstructedFaceUrl(
  descriptor: ReconstructedCardDescriptor,
): Promise<string | null> {
  const cached = getCachedReconstructedUrl(descriptor.signature);
  if (cached) return cached;

  const inflight = reconstructedPending.get(descriptor.signature);
  if (inflight) return inflight;

  const task = (async (): Promise<string | null> => {
    try {
      // 744x1038 gives crisp 2x retina table & zoom clarity while rasterizing fast.
      // `requireInlinedArt` ensures a transient Scryfall art_crop failure keeps the
      // already-loaded Scryfall scan instead of swapping in an empty placeholder box.
      const canvas = await renderCardFrameToCanvas(descriptor.input, {
        width: 744,
        height: 1038,
        requireInlinedArt: true,
      });
      const blob = await new Promise<Blob | null>((resolve) => {
        canvas.toBlob((result) => resolve(result), "image/png");
      });
      if (!blob) return null;
      const url = URL.createObjectURL(blob);
      storeReconstructedUrl(descriptor.signature, url);
      return url;
    } catch {
      return null;
    } finally {
      reconstructedPending.delete(descriptor.signature);
    }
  })();

  reconstructedPending.set(descriptor.signature, task);
  return task;
}

export interface ReconstructedBattlefieldState {
  /** Reconstructed face image blob URLs keyed by `object.handle`. */
  faceUrls: ReadonlyMap<string, string>;
  /** All modified battlefield descriptors keyed by `object.handle` (including pending renders). */
  descriptors: ReadonlyMap<string, ReconstructedCardDescriptor>;
  /** Descriptors whose reconstructed face URL is ready and actively displayed (safe for baked P/T suppression). */
  activeDescriptors: ReadonlyMap<string, ReconstructedCardDescriptor>;
}

/**
 * Reactively renders reconstructed card faces only for battlefield permanents
 * whose live engine characteristics differ from their printed Scryfall card.
 * Identical modified permanents (e.g. 6 Plains under Urborg) share a single
 * cached rasterization.
 */
export function useReconstructedCardFaces(
  battlefieldObjects: readonly PlayerObject[],
  prints: MatchPrints,
): ReconstructedBattlefieldState {
  // Keep `descriptors` referentially stable across snapshots (priority passes,
  // life ticks, unrelated zone updates) whenever the set of (handle -> signature)
  // entries is unchanged so downstream MatchTable memos don't thrash.
  const prevDescriptorsRef = useRef<Map<string, ReconstructedCardDescriptor>>(new Map());
  const descriptors = useMemo(() => {
    const next = new Map<string, ReconstructedCardDescriptor>();
    for (const object of battlefieldObjects) {
      const print = visiblePrint(prints, object);
      const desc = describeReconstructedCard(object, print);
      if (desc) next.set(object.handle, desc);
    }
    const prev = prevDescriptorsRef.current;
    if (prev.size === next.size) {
      let identical = true;
      for (const [handle, desc] of next) {
        if (prev.get(handle)?.signature !== desc.signature) {
          identical = false;
          break;
        }
      }
      if (identical) return prev;
    }
    prevDescriptorsRef.current = next;
    return next;
  }, [battlefieldObjects, prints]);

  const [renderVersion, setRenderVersion] = useState(0);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  // Deduplicate by signature so 10 Plains under Urborg trigger 1 canvas render.
  const uniqueDescriptors = useMemo(() => {
    const bySig = new Map<string, ReconstructedCardDescriptor>();
    for (const desc of descriptors.values()) {
      if (!bySig.has(desc.signature)) bySig.set(desc.signature, desc);
    }
    return bySig;
  }, [descriptors]);

  // Pin active signatures while displayed on this table so LRU eviction never
  // revokes a blob URL currently bound to a 3D card mesh or inspect modal.
  useEffect(() => {
    const pinned = [...uniqueDescriptors.keys()];
    for (const sig of pinned) pinSignature(sig);
    return () => {
      for (const sig of pinned) unpinSignature(sig);
    };
  }, [uniqueDescriptors]);

  useEffect(() => {
    if (uniqueDescriptors.size === 0) return;
    let cancelled = false;
    const missing: ReconstructedCardDescriptor[] = [];

    for (const [sig, desc] of uniqueDescriptors) {
      if (!getCachedReconstructedUrl(sig)) {
        missing.push(desc);
      }
    }

    for (const desc of missing) {
      void renderReconstructedFaceUrl(desc).then((url) => {
        if (cancelled || !mountedRef.current || !url) return;
        setRenderVersion((v) => v + 1);
      });
    }

    return () => {
      cancelled = true;
    };
  }, [uniqueDescriptors]);

  const { faceUrls, activeDescriptors } = useMemo(() => {
    void renderVersion;
    const urls = new Map<string, string>();
    const active = new Map<string, ReconstructedCardDescriptor>();
    for (const [handle, desc] of descriptors) {
      const url = getCachedReconstructedUrl(desc.signature);
      if (url) {
        urls.set(handle, url);
        active.set(handle, desc);
      }
    }
    return { faceUrls: urls, activeDescriptors: active };
  }, [descriptors, renderVersion]);

  return useMemo(
    () => ({ faceUrls, descriptors, activeDescriptors }),
    [faceUrls, descriptors, activeDescriptors],
  );
}
