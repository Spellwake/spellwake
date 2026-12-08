import type { BuilderCard } from "./builder-catalogue";
import { lookupFormatLegality } from "./card-metadata-adapter";
import type { DeckLine, DeckRole } from "./deck-draft";
import { copiesOf } from "./deck-draft";

export type FormatDeckRules = {
  readonly name: string;
  readonly scryfallKey: string | null;
  readonly defaultCopyLimit: number;
  readonly allowsCommander: boolean;
  readonly allowsPlaneswalkerCommander: boolean;
  readonly allowsUncommonCommander: boolean;
  readonly maxManaValue: number | null;
};

const FORMAT_SCRYFALL_KEY: Readonly<Record<string, string>> = {
  alchemy: "alchemy",
  brawl: "brawl",
  "canadian highlander": "vintage",
  commander: "commander",
  "duel commander": "duel",
  gladiator: "gladiator",
  historic: "historic",
  legacy: "legacy",
  modern: "modern",
  oathbreaker: "oathbreaker",
  "old school 93/94": "oldschool",
  pauper: "pauper",
  "pauper commander": "paupercommander",
  "penny dreadful": "penny",
  pioneer: "pioneer",
  predh: "predh",
  premodern: "premodern",
  standard: "standard",
  "standard brawl": "standardbrawl",
  timeless: "timeless",
  "tiny leaders reborn": "tlr",
  "tiny leaders": "tlr",
  tlr: "tlr",
  vintage: "vintage",
  "future standard": "future",
  future: "future",
};

const SINGLETON_FORMATS = new Set([
  "commander",
  "duel commander",
  "pauper commander",
  "predh",
  "oathbreaker",
  "brawl",
  "standard brawl",
  "canadian highlander",
  "gladiator",
  "tiny leaders reborn",
  "tiny leaders",
  "tlr",
]);

const COMMANDER_FORMATS = new Set([
  "commander",
  "duel commander",
  "pauper commander",
  "predh",
  "oathbreaker",
  "brawl",
  "standard brawl",
  "tiny leaders reborn",
  "tiny leaders",
  "tlr",
]);

const PLANESWALKER_COMMANDER_FORMATS = new Set([
  "oathbreaker",
  "brawl",
  "standard brawl",
  "tiny leaders reborn",
  "tiny leaders",
  "tlr",
]);

const MAX_MANA_VALUE_3_FORMATS = new Set([
  "tiny leaders reborn",
  "tiny leaders",
  "tlr",
]);

const WORD_NUMBERS: Readonly<Record<string, number>> = {
  one: 1,
  two: 2,
  three: 3,
  four: 4,
  five: 5,
  six: 6,
  seven: 7,
  eight: 8,
  nine: 9,
  ten: 10,
};

/**
 * Known MTG cards whose oracle text overrides the format copy limit.
 * Used as a fallback when saved deck rows hydrate from Postgres metadata
 * without full oracle text.
 */
const KNOWN_CARD_COPY_LIMITS: Readonly<Record<string, number>> = {
  plains: Infinity,
  island: Infinity,
  swamp: Infinity,
  mountain: Infinity,
  forest: Infinity,
  wastes: Infinity,
  "snow-covered plains": Infinity,
  "snow-covered island": Infinity,
  "snow-covered swamp": Infinity,
  "snow-covered mountain": Infinity,
  "snow-covered forest": Infinity,
  "relentless rats": Infinity,
  "shadowborn apostle": Infinity,
  "rat colony": Infinity,
  "persistent petitioners": Infinity,
  "dragon's approach": Infinity,
  "slime against humanity": Infinity,
  "templar knight": Infinity,
  "hare apparent": Infinity,
  "cid, timeless artificer": Infinity,
  "seven dwarves": 7,
  "nazgûl": 9,
  "nazgul": 9,
};

/** Normalizes a format label and returns its deckbuilding ruleset. */
export function formatRulesFor(formatName: string): FormatDeckRules {
  const key = formatName.trim().toLowerCase();
  return {
    name: formatName,
    scryfallKey: FORMAT_SCRYFALL_KEY[key] ?? null,
    defaultCopyLimit: SINGLETON_FORMATS.has(key) ? 1 : 4,
    allowsCommander: COMMANDER_FORMATS.has(key),
    allowsPlaneswalkerCommander: PLANESWALKER_COMMANDER_FORMATS.has(key),
    allowsUncommonCommander: key === "pauper commander",
    maxManaValue: MAX_MANA_VALUE_3_FORMATS.has(key) ? 3 : null,
  };
}

/** Whether a card is legal (or restricted) in the selected format. */
export function isCardLegalInFormat(
  card: Pick<BuilderCard, "legality"> | undefined,
  formatName: string,
): boolean {
  if (!card?.legality) return true;
  const verdict = lookupFormatLegality(card.legality, formatName);
  return verdict !== "not-legal";
}

/**
 * Computes the maximum number of copies of a card allowed in a deck for the
 * given format, honoring:
 * - Basic lands (unlimited)
 * - Oracle text "A deck can have any number of cards named ..." (unlimited)
 * - Oracle text "A deck can have up to N cards named ..." (e.g. Seven Dwarves = 7, Nazgul = 9)
 * - Vintage restricted cards (1)
 * - Singleton vs. 4-of format defaults
 */
export function copyLimitForCard(
  card: Pick<BuilderCard, "type" | "rules" | "legality"> | undefined,
  formatName: string,
  cardName?: string,
): number {
  const format = formatRulesFor(formatName);
  const normalizedName = cardName?.trim().replaceAll("’", "'").toLowerCase();
  if (normalizedName && normalizedName in KNOWN_CARD_COPY_LIMITS) {
    return KNOWN_CARD_COPY_LIMITS[normalizedName]!;
  }
  if (!card) return format.defaultCopyLimit;

  const mainTypes = card.type.split(" — ")[0] ?? card.type;
  if (/\bBasic\b/.test(mainTypes) && /\bLand\b/.test(mainTypes)) {
    return Infinity;
  }

  if (/A deck can have any number of cards named\b/i.test(card.rules)) {
    return Infinity;
  }

  const upToMatch = card.rules.match(
    /A deck can have up to (one|two|three|four|five|six|seven|eight|nine|ten|\d+) cards named\b/i,
  );
  if (upToMatch?.[1]) {
    const raw = upToMatch[1].toLowerCase();
    const parsed = WORD_NUMBERS[raw] ?? Number.parseInt(raw, 10);
    if (Number.isFinite(parsed) && parsed > 0) return parsed;
  }

  if (
    formatName.trim().toLowerCase() === "vintage" &&
    card.legality?.["vintage"]?.toLowerCase() === "restricted"
  ) {
    return 1;
  }

  return format.defaultCopyLimit;
}

/** Total copies of a card across active deck sections (excluding Considering). */
export function activeDeckCopiesOf(
  entries: readonly DeckLine[],
  cardName: string,
): bigint {
  const target = cardName.trim().replaceAll("’", "'").toLowerCase();
  return entries
    .filter(
      (entry) =>
        entry.section !== "considering" &&
        entry.name.trim().replaceAll("’", "'").toLowerCase() === target,
    )
    .reduce((sum, entry) => sum + copiesOf(entry), 0n);
}

/** Returns a human-readable block reason if adding another copy would exceed the card's limit. */
export function copyLimitBlockReason(
  entries: readonly DeckLine[],
  cardName: string,
  card: Pick<BuilderCard, "type" | "rules" | "legality"> | undefined,
  formatName: string,
  additionalCopies = 1n,
): string | null {
  const limit = copyLimitForCard(card, formatName, cardName);
  if (!Number.isFinite(limit)) return null;
  const current = activeDeckCopiesOf(entries, cardName);
  if (current + additionalCopies <= BigInt(limit)) return null;

  if (
    formatName.trim().toLowerCase() === "vintage" &&
    card?.legality?.["vintage"]?.toLowerCase() === "restricted"
  ) {
    return "Restricted to 1 copy in Vintage.";
  }
  if (limit === 1) {
    return `${formatName} allows 1 copy.`;
  }
  return `Up to ${limit} copies allowed.`;
}

/** Whether a card can be assigned as a Companion. */
export function canBeCompanion(
  card: Pick<BuilderCard, "rules"> | undefined,
): boolean {
  return Boolean(card && /^Companion\b/m.test(card.rules));
}

/** Whether a card can serve as a Commander (or Background partner) in this format. */
export function canBeCommander(
  card: Pick<BuilderCard, "type" | "rules" | "rarity"> &
    Partial<Pick<BuilderCard, "manaValue">> | undefined,
  formatName: string,
): boolean {
  if (!card) return false;
  const rules = formatRulesFor(formatName);
  if (!rules.allowsCommander) return false;
  if (
    rules.maxManaValue !== null &&
    typeof card.manaValue === "number" &&
    card.manaValue > rules.maxManaValue
  ) {
    return false;
  }

  const [superAndTypes = "", subTypes = ""] = card.type.split(" — ");
  const isLegendary = /\bLegendary\b/.test(superAndTypes);
  const isCreature = /\bCreature\b/.test(superAndTypes);
  const isPlaneswalker = /\bPlaneswalker\b/.test(superAndTypes);
  const isBackground = /\bBackground\b/.test(subTypes);
  const isVehicleOrSpacecraft = /\b(Vehicle|Spacecraft)\b/.test(subTypes);

  if (rules.allowsUncommonCommander) {
    // Pauper Commander (PDH): any uncommon creature (or uncommon Background partner) may be your commander.
    if (!isCreature && !isBackground) return false;
    return !card.rarity || card.rarity.trim().toLowerCase() === "uncommon";
  }
  if (isLegendary && isCreature) return true;
  if (rules.allowsPlaneswalkerCommander && isLegendary && isPlaneswalker) {
    return true;
  }
  if (rules.maxManaValue !== null && isLegendary && isVehicleOrSpacecraft) {
    return true;
  }
  if (/\bcan be your commander\b/i.test(card.rules)) return true;
  if (isLegendary && isBackground) return true;
  return false;
}

const hasGenericPartner = (rules: string): boolean =>
  /(?:^|\n)Partner(?:\s*\(|$)/m.test(rules) && !/\bPartner with\b/i.test(rules);

const partnerWithTarget = (rules: string): string | null => {
  const match = rules.match(/\bPartner with ([^(\n]+)/i);
  return match?.[1]?.trim().toLowerCase() ?? null;
};

const hasFriendsForever = (rules: string): boolean =>
  /\bFriends forever\b/i.test(rules);

const hasChooseBackground = (rules: string): boolean =>
  /\bChoose a Background\b/i.test(rules);

const isBackgroundEnchantment = (type: string): boolean =>
  /\bBackground\b/.test(type.split(" — ")[1] ?? "");

const hasDoctorsCompanion = (rules: string): boolean =>
  /\bDoctor's companion\b/i.test(rules);

const isTimeLordDoctor = (type: string): boolean => {
  const sub = type.split(" — ")[1] ?? "";
  return /\bTime Lord\b/.test(sub) && /\bDoctor\b/.test(sub);
};

/**
 * Whether two cards can legally pair as dual commanders (Partner, Partner with,
 * Friends forever, Choose a Background + Background, or Time Lord Doctor +
 * Doctor's companion).
 */
export function canPairAsCommanders(
  first: Pick<BuilderCard, "name" | "type" | "rules"> | undefined,
  second: Pick<BuilderCard, "name" | "type" | "rules"> | undefined,
): boolean {
  if (!first || !second) return false;

  if (hasGenericPartner(first.rules) && hasGenericPartner(second.rules)) {
    return true;
  }

  const firstPartner = partnerWithTarget(first.rules);
  const secondPartner = partnerWithTarget(second.rules);
  if (
    firstPartner &&
    secondPartner &&
    firstPartner === second.name.toLowerCase() &&
    secondPartner === first.name.toLowerCase()
  ) {
    return true;
  }

  if (hasFriendsForever(first.rules) && hasFriendsForever(second.rules)) {
    return true;
  }

  if (
    (hasChooseBackground(first.rules) && isBackgroundEnchantment(second.type)) ||
    (hasChooseBackground(second.rules) && isBackgroundEnchantment(first.type))
  ) {
    return true;
  }

  if (
    (hasDoctorsCompanion(first.rules) && isTimeLordDoctor(second.type)) ||
    (hasDoctorsCompanion(second.rules) && isTimeLordDoctor(first.type))
  ) {
    return true;
  }

  return false;
}

/**
 * Determines which role (commander or companion) a card can take in this deck,
 * and whether assigning it is currently allowed or blocked.
 */
export function evaluateRoleAssignment(
  card: Pick<BuilderCard, "name" | "type" | "rules" | "rarity"> | undefined,
  formatName: string,
  entries: readonly DeckLine[],
  lookup: (name: string) => BuilderCard | undefined,
): { role: DeckRole; label: string; block: string | null } | null {
  if (!card) return null;

  if (canBeCompanion(card)) {
    const existing = entries.some((e) => e.section === "companion");
    return {
      role: "companion",
      label: "Set as Companion",
      block: existing ? "Remove the current companion first." : null,
    };
  }

  if (!canBeCommander(card, formatName)) return null;

  const commanders = entries.filter((e) => e.section === "commander");
  if (commanders.length === 0) {
    // A Background enchantment alone cannot be the sole commander without a creature with Choose a Background.
    if (isBackgroundEnchantment(card.type)) {
      return {
        role: "commander",
        label: "Set as Partner Commander",
        block: "Choose a commander with Choose a Background first.",
      };
    }
    return {
      role: "commander",
      label: "Set as Commander",
      block: null,
    };
  }

  if (commanders.length === 1) {
    const existingEntry = commanders[0]!;
    if (
      existingEntry.name.trim().toLowerCase() ===
      card.name.trim().toLowerCase()
    ) {
      return {
        role: "commander",
        label: "Set as Commander",
        block: "Already set as your commander.",
      };
    }
    const existingCard = lookup(existingEntry.name);
    if (canPairAsCommanders(existingCard, card)) {
      return {
        role: "commander",
        label: "Set as Partner Commander",
        block: null,
      };
    }
    return {
      role: "commander",
      label: "Set as Commander",
      block: "Remove the current commander first.",
    };
  }

  return {
    role: "commander",
    label: "Set as Commander",
    block: "Maximum of 2 commanders reached.",
  };
}

export type DeckLegalityReport = {
  readonly isLegal: boolean;
  readonly issues: readonly string[];
};

const EXACT_100_FORMATS = new Set([
  "commander",
  "duel commander",
  "pauper commander",
  "predh",
  "brawl",
]);

const EXACT_60_COMMANDER_FORMATS = new Set(["standard brawl", "oathbreaker"]);

const EXACT_50_COMMANDER_FORMATS = new Set([
  "tiny leaders reborn",
  "tiny leaders",
  "tlr",
]);

const MIN_100_FORMATS = new Set(["canadian highlander", "gladiator"]);

const BASIC_SUBTYPE_COLOR: Readonly<Record<string, string>> = {
  plains: "W",
  island: "U",
  swamp: "B",
  mountain: "R",
  forest: "G",
};

function colorIdentityOf(
  card: Pick<BuilderCard, "colors" | "rules" | "type" | "colorIdentity"> | undefined,
): Set<string> {
  const out = new Set<string>();
  if (!card) return out;
  if (card.colorIdentity && card.colorIdentity.length > 0) {
    for (const c of card.colorIdentity) {
      if (c === "W" || c === "U" || c === "B" || c === "R" || c === "G") {
        out.add(c);
      }
    }
    return out;
  }
  for (const c of card.colors) {
    if (c === "W" || c === "U" || c === "B" || c === "R" || c === "G") {
      out.add(c);
    }
  }
  // Basic land subtypes confer color identity (CR 903.5d), e.g. Island, Breeding Pool, Triomes.
  const subTypes = (card.type.split(/[—-]/)[1] ?? "").toLowerCase().split(/\s+/);
  for (const sub of subTypes) {
    const mapped = BASIC_SUBTYPE_COLOR[sub];
    if (mapped) out.add(mapped);
  }
  // Scan mana pips in rules text while ignoring reminder text in parentheses (e.g. Extort).
  const stripped = card.rules.replace(/\([^)]*\)/g, "");
  for (const match of stripped.matchAll(/\{([^}]+)\}/g)) {
    for (const part of (match[1] ?? "").toUpperCase().split("/")) {
      if (part === "W" || part === "U" || part === "B" || part === "R" || part === "G") {
        out.add(part);
      }
    }
  }
  return out;
}

/**
 * Evaluates whole-deck legality for the active format across deck size,
 * commander presence, banned/not-legal cards, copy limits, commander color
 * identity, sideboard size, and Canadian Highlander points.
 */
export function evaluateDeckLegality({
  entries,
  formatName,
  lookup,
  legalityOf,
  canlanderPoints,
}: {
  entries: readonly DeckLine[];
  formatName: string;
  lookup: (name: string) => BuilderCard | undefined;
  legalityOf?: ((name: string) => "legal" | "not-legal" | "unknown") | undefined;
  canlanderPoints?: { total: number; budget: number } | null | undefined;
}): DeckLegalityReport {
  const issues: string[] = [];
  const key = formatName.trim().toLowerCase();
  const rules = formatRulesFor(formatName);

  const activeEntries = entries.filter((e) => e.section !== "considering");
  const commanders = activeEntries.filter((e) => e.section === "commander");
  const mainEntries = activeEntries.filter((e) => e.section === "main");
  const sideboardEntries = activeEntries.filter((e) => e.section === "sideboard");

  const sumCopies = (list: readonly DeckLine[]): number =>
    Number(list.reduce((acc, e) => acc + copiesOf(e), 0n));

  const commanderCount = sumCopies(commanders);
  const mainCount = sumCopies(mainEntries);
  const sideboardCount = sumCopies(sideboardEntries);
  const deckSize = mainCount + commanderCount;

  // 1. Commander presence / disallowed commander section
  if (rules.allowsCommander && commanderCount === 0) {
    issues.push("Add a commander.");
  } else if (!rules.allowsCommander && commanderCount > 0) {
    issues.push(`${formatName} does not use a commander.`);
  }

  // 2. Deck & sideboard size
  if (EXACT_100_FORMATS.has(key)) {
    if (deckSize !== 100) {
      issues.push(
        `${formatName} decks need exactly 100 cards (${deckSize}/100).`,
      );
    }
    if (sideboardCount > 0) {
      issues.push(`${formatName} does not use a sideboard.`);
    }
  } else if (EXACT_60_COMMANDER_FORMATS.has(key)) {
    if (deckSize !== 60) {
      issues.push(
        `${formatName} decks need exactly 60 cards (${deckSize}/60).`,
      );
    }
    if (sideboardCount > 0) {
      issues.push(`${formatName} does not use a sideboard.`);
    }
  } else if (EXACT_50_COMMANDER_FORMATS.has(key)) {
    if (deckSize !== 50) {
      issues.push(
        `${formatName} decks need exactly 50 cards (${deckSize}/50).`,
      );
    }
    if (sideboardCount > 10) {
      issues.push(`Sideboard can have at most 10 cards (${sideboardCount}/10).`);
    }
  } else if (MIN_100_FORMATS.has(key)) {
    if (mainCount < 100) {
      issues.push(
        `${formatName} decks need at least 100 cards (${mainCount}/100).`,
      );
    }
    if (sideboardCount > 0) {
      issues.push(`${formatName} does not use a sideboard.`);
    }
  } else {
    if (mainCount < 60) {
      issues.push(`Main deck needs at least 60 cards (${mainCount}/60).`);
    }
    if (sideboardCount > 15) {
      issues.push(`Sideboard can have at most 15 cards (${sideboardCount}/15).`);
    }
  }

  // 3. Banned / not-legal cards & copy limits (deduped by card name)
  const illegalNames: string[] = [];
  const overCopyNames: string[] = [];
  const offColorNames: string[] = [];
  const overManaValueNames: string[] = [];
  const seenNames = new Set<string>();

  const commanderColors = new Set<string>();
  if (rules.allowsCommander && commanders.length > 0) {
    for (const cmd of commanders) {
      const card = lookup(cmd.name);
      for (const c of colorIdentityOf(card)) commanderColors.add(c);
    }
  }
  const canCheckColorIdentity =
    rules.allowsCommander &&
    commanders.length > 0 &&
    commanders.every((cmd) => Boolean(lookup(cmd.name)));

  for (const entry of activeEntries) {
    const norm = entry.name.trim().replaceAll("’", "'").toLowerCase();
    if (seenNames.has(norm)) continue;
    seenNames.add(norm);

    const card = lookup(entry.name);
    const isIllegal = legalityOf
      ? legalityOf(entry.name) === "not-legal"
      : !isCardLegalInFormat(card, formatName);
    if (isIllegal) {
      illegalNames.push(entry.name);
    }

    const limit = copyLimitForCard(card, formatName, entry.name);
    if (Number.isFinite(limit)) {
      const count = activeDeckCopiesOf(activeEntries, entry.name);
      if (count > BigInt(limit)) {
        overCopyNames.push(entry.name);
      }
    }

    if (canCheckColorIdentity && entry.section !== "commander" && card) {
      const cardColors = colorIdentityOf(card);
      for (const c of cardColors) {
        if (!commanderColors.has(c)) {
          offColorNames.push(entry.name);
          break;
        }
      }
    }

    if (
      rules.maxManaValue !== null &&
      card &&
      card.manaValue > rules.maxManaValue
    ) {
      overManaValueNames.push(entry.name);
    }
  }

  if (illegalNames.length === 1) {
    issues.push(`${illegalNames[0]} isn’t legal in ${formatName}.`);
  } else if (illegalNames.length > 1) {
    const preview = illegalNames.slice(0, 4).join(", ");
    const extra = illegalNames.length - 4;
    issues.push(
      extra > 0
        ? `Not legal in ${formatName}: ${preview}, and ${extra} more.`
        : `Not legal in ${formatName}: ${preview}.`,
    );
  }

  if (overCopyNames.length === 1) {
    issues.push(`Too many copies of ${overCopyNames[0]}.`);
  } else if (overCopyNames.length > 1) {
    issues.push(`${overCopyNames.length} cards exceed the copy limit.`);
  }

  if (offColorNames.length === 1) {
    issues.push(`${offColorNames[0]} is outside your commander’s color identity.`);
  } else if (offColorNames.length > 1) {
    issues.push(
      `${offColorNames.length} cards are outside your commander’s color identity.`,
    );
  }

  if (rules.maxManaValue !== null) {
    if (overManaValueNames.length === 1) {
      issues.push(
        `${overManaValueNames[0]} exceeds ${formatName}’s mana value ${rules.maxManaValue} limit.`,
      );
    } else if (overManaValueNames.length > 1) {
      issues.push(
        `${overManaValueNames.length} cards exceed ${formatName}’s mana value ${rules.maxManaValue} limit.`,
      );
    }
  }

  // 4. Canadian Highlander points budget
  if (canlanderPoints && canlanderPoints.total > canlanderPoints.budget) {
    issues.push(
      `Canadian Highlander points exceed ${canlanderPoints.budget} (${canlanderPoints.total}/${canlanderPoints.budget}).`,
    );
  }

  return { isLegal: issues.length === 0, issues };
}

const CONSTRUCTED_INFER_ORDER = [
  "standard",
  "pioneer",
  "modern",
  "pauper",
  "legacy",
  "vintage",
] as const;

/**
 * Infers the most likely format for an imported decklist based on its structure
 * (commander section, 100-card singleton vs 60-card constructed) and card
 * legality cascade (Standard -> Pioneer -> Modern -> Pauper -> Legacy -> Vintage).
 */
export function inferDeckFormat<F extends { id: string; name: string }>({
  entries,
  formats,
  lookup,
}: {
  entries: readonly {
    name?: string;
    definitionId?: string;
    section: string;
    quantity: string;
  }[];
  formats: readonly F[];
  lookup: (entry: { name?: string; definitionId?: string }) => BuilderCard | undefined;
}): F | null {
  if (entries.length === 0 || formats.length === 0) return null;
  const byKey = new Map(
    formats.map((f) => [f.name.trim().toLowerCase(), f] as const),
  );

  const active = entries.filter((e) => e.section !== "considering");
  const hasCommander = active.some((e) => e.section === "commander");
  if (hasCommander) {
    return byKey.get("commander") ?? null;
  }

  // Aggregate copies per card across sections/printings so split printings or main+sideboard
  // don't bypass singleton / copy-limit inference.
  const totalsByKey = new Map<string, { qty: number; card: BuilderCard | undefined }>();
  let totalActive = 0;
  for (const e of active) {
    const qty = Number.parseInt(e.quantity, 10) || 0;
    totalActive += qty;
    const card = lookup(e);
    const idKey =
      e.definitionId ??
      (card?.name ?? e.name ?? "").trim().replaceAll("’", "'").toLowerCase();
    const prev = totalsByKey.get(idKey);
    totalsByKey.set(idKey, {
      qty: (prev?.qty ?? 0) + qty,
      card: prev?.card ?? card,
    });
  }

  let nonBasicMaxQty = 0;
  for (const { qty, card } of totalsByKey.values()) {
    const normName = card?.name.trim().replaceAll("’", "'").toLowerCase() ?? "";
    const mainType = (card?.type ?? "").split(" — ")[0] ?? "";
    const isBasic =
      normName in KNOWN_CARD_COPY_LIMITS ||
      (/\bBasic\b/.test(mainType) && /\bLand\b/.test(mainType));
    if (!isBasic && qty > nonBasicMaxQty) nonBasicMaxQty = qty;
  }

  if (totalActive >= 95 && nonBasicMaxQty <= 1) {
    return byKey.get("canadian highlander") ?? byKey.get("commander") ?? null;
  }

  const knownCards = [...totalsByKey.values()].filter(
    (item): item is { qty: number; card: BuilderCard } =>
      Boolean(item.card?.legality),
  );
  if (knownCards.length === 0) return null;

  for (const formatKey of CONSTRUCTED_INFER_ORDER) {
    const format = byKey.get(formatKey);
    if (!format) continue;
    const allLegal = knownCards.every(({ qty, card }) => {
      if (!isCardLegalInFormat(card, format.name)) return false;
      const limit = copyLimitForCard(card, format.name, card.name);
      return qty <= limit;
    });
    if (allLegal) return format;
  }

  return byKey.get("vintage") ?? null;
}
