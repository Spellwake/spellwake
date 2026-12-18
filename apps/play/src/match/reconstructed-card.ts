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
import { visiblePrint, type MatchPrint, type MatchPrints } from "./match-prints";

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

const KNOWN_LAND_SUBTYPES = new Set<string>([
  "Plains",
  "Island",
  "Swamp",
  "Mountain",
  "Forest",
  "Cave",
  "Desert",
  "Gate",
  "Lair",
  "Locus",
  "Mine",
  "Planet",
  "Power-Plant",
  "Sphere",
  "Tower",
  "Town",
  "Urza's",
]);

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
  "Clue",
  "Contraption",
  "Equipment",
  "Food",
  "Fortification",
  "Gold",
  "Incubator",
  "Infinity",
  "Junk",
  "Lander",
  "Map",
  "Powerstone",
  "Spacecraft",
  "Stone",
  "Treasure",
  "Vehicle",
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
]);

const SPECIAL_KEYWORD_LABELS: Readonly<Record<string, string>> = {
  "first-strike": "First strike",
  "double-strike": "Double strike",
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
  const label = formatKeywordLabel(keyword);
  const pattern = new RegExp(`\\b${escapeRegExp(label)}\\b`, "i");
  if (pattern.test(rulesText)) return true;
  // Also recognize "Protection from all colors" / "Protection from everything" for individual color prots.
  if (
    keyword.startsWith("protection-from-") &&
    /\bprotection from (?:all colors|everything|each color)\b/i.test(rulesText)
  ) {
    return true;
  }
  return false;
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
  const hasManaCost = Boolean(manaCost && manaCost.trim().length > 0);
  if (!hasManaCost) {
    if (isTransformedBack) return false;
    // Pure non-creature lands have no printed color indicator (only Dryad Arbor is a colored Land Creature).
    if (parsedType.cardTypes.has("land") && !parsedType.cardTypes.has("creature")) {
      return liveColors.length > 0;
    }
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

  // Preserve printed artifact subtypes (Equipment, Vehicle, Treasure, etc.) while still an Artifact.
  if (liveCardTypes.has("artifact")) {
    for (const sub of parsed.subtypes) {
      if (KNOWN_ARTIFACT_SUBTYPES.has(sub)) pushUnique(sub);
    }
  }

  // Live enchantment subtypes
  if (liveCardTypes.has("enchantment")) {
    for (const sub of props.enchantmentTypes ?? []) pushUnique(sub);
  }

  // Live land subtypes — basic land subtypes in canonical WUBRG order first, then nonbasic land subtypes.
  if (liveCardTypes.has("land")) {
    for (const basic of BASIC_LAND_ORDER) {
      if (props.landTypes.includes(basic)) pushUnique(basic);
    }
    for (const sub of props.landTypes) pushUnique(sub);
  }

  // Live creature subtypes
  if (liveCardTypes.has("creature") || liveCardTypes.has("kindred") || liveCardTypes.has("tribal")) {
    for (const sub of props.creatureTypes) pushUnique(sub);
  }

  // Live planeswalker subtypes
  if (liveCardTypes.has("planeswalker")) {
    for (const sub of props.planeswalkerTypes ?? []) pushUnique(sub);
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
  if (print.backUrl && print.backUrl.includes("/normal/")) {
    return print.backUrl.replace("/normal/", "/art_crop/");
  }
  return print.artCropUrl;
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
  const isTransformedBack = Boolean(object.transformFace?.backFaceUp);
  const artUrl = print
    ? isTransformedBack
      ? resolveBackArtCropUrl(print)
      : print.artCropUrl
    : null;
  if (!artUrl) return null;

  const parsed = parsePrintedTypeLine(printed.typeLine);

  // 1. Compare supertypes
  const liveSupertypes = new Set<string>(props.supertypes);
  const supertypesChanged = !setsEqual(parsed.supertypes, liveSupertypes);

  // 2. Compare card types
  const liveCardTypes = new Set<string>(props.cardTypes);
  const cardTypesChanged = !setsEqual(parsed.cardTypes, liveCardTypes);

  // 3. Compare land subtypes
  const printedLandTypes = new Set<string>(
    parsed.subtypes.filter((s) => KNOWN_LAND_SUBTYPES.has(s)).map(normalizeSubtypeToken),
  );
  const liveLandTypes = new Set<string>(props.landTypes.map(normalizeSubtypeToken));
  const landTypesChanged = !setsEqual(printedLandTypes, liveLandTypes);

  // 4. Compare enchantment subtypes
  const printedEnchTypes = new Set<string>(
    parsed.subtypes.filter((s) => KNOWN_ENCHANTMENT_SUBTYPES.has(s)).map(normalizeSubtypeToken),
  );
  const liveEnchTypes = new Set<string>((props.enchantmentTypes ?? []).map(normalizeSubtypeToken));
  const enchTypesChanged = !setsEqual(printedEnchTypes, liveEnchTypes);

  // 5. Compare planeswalker subtypes (when planeswalker)
  const livePwTypes = new Set<string>((props.planeswalkerTypes ?? []).map(normalizeSubtypeToken));
  const printedNonCreatureKnown = new Set<string>([
    ...printedLandTypes,
    ...printedEnchTypes,
    ...parsed.subtypes.filter((s) => KNOWN_ARTIFACT_SUBTYPES.has(s)).map(normalizeSubtypeToken),
    ...parsed.subtypes.filter((s) => KNOWN_SPELL_SUBTYPES.has(s)).map(normalizeSubtypeToken),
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

  // 6. Compare creature subtypes
  const printedCreatureTypes =
    parsed.cardTypes.has("creature") || parsed.cardTypes.has("kindred") || parsed.cardTypes.has("tribal")
      ? new Set<string>(
          parsed.subtypes
            .map(normalizeSubtypeToken)
            .filter((s) => !printedNonCreatureKnown.has(s) && !printedPwTypes.has(s)),
        )
      : new Set<string>();
  const liveCreatureTypes = new Set<string>(props.creatureTypes.map(normalizeSubtypeToken));
  const creatureTypesChanged = !setsEqual(printedCreatureTypes, liveCreatureTypes);

  // 7. Compare colors
  const liveColors = liveWubrgColors(props);
  const hasColorChange = colorsChanged(
    printed.manaCost,
    printed.rulesText,
    parsed,
    liveColors,
    isTransformedBack,
  );

  // 8. Check abilities removed (Blood Moon / Harbinger / Humility / Dress Down / Oko)
  const abilitiesRemoved = props.abilitiesRemoved === true;

  // 9. Check statically granted keywords (excluding printed keywords and keyword counters)
  const grantedKeywords = props.keywords
    .filter(
      (kw) =>
        !IGNORED_KEYWORDS.has(kw) &&
        !hasPrintedKeyword(printed.rulesText, kw) &&
        !hasKeywordCounter(object, kw),
    )
    .map(formatKeywordLabel);

  const changed =
    supertypesChanged ||
    cardTypesChanged ||
    landTypesChanged ||
    enchTypesChanged ||
    pwTypesChanged ||
    creatureTypesChanged ||
    hasColorChange ||
    abilitiesRemoved ||
    grantedKeywords.length > 0;

  if (!changed) return null;

  // Reconstruct live type line, rules text, frame accent, and P/T box.
  const effectiveTypeLine = buildEffectiveTypeLine(parsed, props);
  const liveBasicLands = BASIC_LAND_ORDER.filter((t) => props.landTypes.includes(t));
  const addedBasicLands = liveBasicLands.filter(
    (t) => !printedLandTypes.has(normalizeSubtypeToken(t)),
  );

  const rulesParagraphs: string[] = [];
  if (abilitiesRemoved) {
    // Printed abilities were stripped (CR 305.7 or Layer 6 AbilityRemoval::All).
    // Show only surviving intrinsic basic land mana + any statically granted keywords.
    if (liveCardTypes.has("land") && liveBasicLands.length > 0) {
      const manaLine = formatIntrinsicLandManaSentence(liveBasicLands);
      if (manaLine) rulesParagraphs.push(manaLine);
    }
    if (grantedKeywords.length > 0) {
      rulesParagraphs.push(grantedKeywords.join(", "));
    }
  } else {
    const baseText = printed.rulesText.trim();
    const isPureBasicReminder = /^\(\{T\}: Add [^)]+\.\)$/.test(baseText);
    if (liveCardTypes.has("land") && addedBasicLands.length > 0 && (!baseText || isPureBasicReminder)) {
      const manaLine = formatIntrinsicLandManaSentence(liveBasicLands);
      if (manaLine) rulesParagraphs.push(manaLine);
    } else {
      if (baseText) rulesParagraphs.push(baseText);
      if (liveCardTypes.has("land") && addedBasicLands.length > 0) {
        const manaLine = formatIntrinsicLandManaSentence(addedBasicLands);
        if (manaLine) rulesParagraphs.push(manaLine);
      }
    }
    if (grantedKeywords.length > 0) {
      rulesParagraphs.push(grantedKeywords.join(", "));
    }
  }

  const effectiveOracleText = rulesParagraphs.join("\n");

  const isCreatureNow = liveCardTypes.has("creature");
  const wasCreature = parsed.cardTypes.has("creature");
  // Bake live P/T when a noncreature became a creature (Oko Elk / animated land)
  // or when printed abilities were removed (Humility 1/1, Oko 3/3). Otherwise keep
  // printed P/T in the box so temporary +1/+1 pumps don't force re-rasterization.
  const useLivePt = isCreatureNow && (!wasCreature || abilitiesRemoved);
  const bakedPower = isCreatureNow
    ? (useLivePt ? props.power : printed.printedPower ?? props.power)
    : null;
  const bakedToughness = isCreatureNow
    ? (useLivePt ? props.toughness : printed.printedToughness ?? props.toughness)
    : null;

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
  for (const eff of print?.frameEffects ?? []) {
    const lower = eff.toLowerCase();
    if (
      VALID_FRAME_EFFECTS.has(lower) &&
      !frameEffects.includes(lower as CardFrameEffect | "enchantment") &&
      (lower !== "snow" || liveSupertypes.has("snow"))
    ) {
      frameEffects.push(lower as CardFrameEffect | "enchantment");
    }
  }
  if (print?.isUniversesBeyond && !frameEffects.includes("universesbeyond")) {
    frameEffects.push("universesbeyond");
  }

  const rarity = normalizeRarity(print?.rarity);
  const borderColor = normalizeBorder(print?.treatment.borderColor);
  const setCode = print?.setCode ? print.setCode.toUpperCase() : "SWK";
  const language = print?.language ? print.language.toUpperCase() : "EN";

  const input: CardFaceFrameInput = {
    kind: "card_face",
    layout: "normal",
    rarity,
    frameAccent,
    frameStyle: "modern",
    borderColor,
    frameEffects: frameEffects.length > 0 ? frameEffects : null,
    securityStamp: print?.isUniversesBeyond ? "triangle" : "auto",
    setSymbolUrl: print?.setIconUrl ?? null,
    collector: {
      number: print?.collectorNumber ?? null,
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
    print?.externalPrintingRef ?? artUrl,
    isTransformedBack ? 1 : 0,
    rarity,
    borderColor,
    frameAccent,
    frameEffects,
    setCode,
    print?.collectorNumber ?? "",
    print?.setIconUrl ?? "",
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
  if (reconstructedUrlCache.size > MAX_RECONSTRUCTED_CACHE) {
    const oldest = reconstructedUrlCache.entries().next().value;
    if (oldest) {
      const [oldKey, oldUrl] = oldest;
      reconstructedUrlCache.delete(oldKey);
      URL.revokeObjectURL(oldUrl);
    }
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
      const canvas = await renderCardFrameToCanvas(descriptor.input, {
        width: 744,
        height: 1038,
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
  /** Descriptors for modified battlefield permanents keyed by `object.handle`. */
  descriptors: ReadonlyMap<string, ReconstructedCardDescriptor>;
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
  const descriptors = useMemo(() => {
    const map = new Map<string, ReconstructedCardDescriptor>();
    for (const object of battlefieldObjects) {
      const print = visiblePrint(prints, object);
      const desc = describeReconstructedCard(object, print);
      if (desc) map.set(object.handle, desc);
    }
    return map;
  }, [battlefieldObjects, prints]);

  const [renderedBySig, setRenderedBySig] = useState<ReadonlyMap<string, string>>(
    () => new Map(),
  );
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

  useEffect(() => {
    if (uniqueDescriptors.size === 0) return;
    let cancelled = false;
    const missing: ReconstructedCardDescriptor[] = [];
    const immediateUpdates = new Map<string, string>();

    for (const [sig, desc] of uniqueDescriptors) {
      const cached = getCachedReconstructedUrl(sig);
      if (cached) {
        if (renderedBySig.get(sig) !== cached) {
          immediateUpdates.set(sig, cached);
        }
      } else {
        missing.push(desc);
      }
    }

    if (immediateUpdates.size > 0) {
      setRenderedBySig((prev) => {
        const next = new Map(prev);
        for (const [sig, url] of immediateUpdates) next.set(sig, url);
        return next;
      });
    }

    for (const desc of missing) {
      void renderReconstructedFaceUrl(desc).then((url) => {
        if (cancelled || !mountedRef.current || !url) return;
        setRenderedBySig((prev) => {
          if (prev.get(desc.signature) === url) return prev;
          const next = new Map(prev);
          next.set(desc.signature, url);
          return next;
        });
      });
    }

    return () => {
      cancelled = true;
    };
  }, [uniqueDescriptors, renderedBySig]);

  const faceUrls = useMemo(() => {
    const out = new Map<string, string>();
    for (const [handle, desc] of descriptors) {
      const url = getCachedReconstructedUrl(desc.signature) ?? renderedBySig.get(desc.signature);
      if (url) out.set(handle, url);
    }
    return out;
  }, [descriptors, renderedBySig]);

  return useMemo(
    () => ({ faceUrls, descriptors }),
    [faceUrls, descriptors],
  );
}
