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
  premodern: "premodern",
  standard: "standard",
  "standard brawl": "standardbrawl",
  timeless: "timeless",
  vintage: "vintage",
};

const SINGLETON_FORMATS = new Set([
  "commander",
  "duel commander",
  "pauper commander",
  "oathbreaker",
  "brawl",
  "standard brawl",
  "canadian highlander",
  "gladiator",
]);

const COMMANDER_FORMATS = new Set([
  "commander",
  "duel commander",
  "pauper commander",
  "oathbreaker",
  "brawl",
  "standard brawl",
]);

const PLANESWALKER_COMMANDER_FORMATS = new Set([
  "oathbreaker",
  "brawl",
  "standard brawl",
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
  card: Pick<BuilderCard, "type" | "rules"> | undefined,
  formatName: string,
): boolean {
  if (!card) return false;
  const rules = formatRulesFor(formatName);
  if (!rules.allowsCommander) return false;

  const [superAndTypes = "", subTypes = ""] = card.type.split(" — ");
  const isLegendary = /\bLegendary\b/.test(superAndTypes);
  const isCreature = /\bCreature\b/.test(superAndTypes);
  const isPlaneswalker = /\bPlaneswalker\b/.test(superAndTypes);
  const isBackground = /\bBackground\b/.test(subTypes);

  if (isLegendary && isCreature) return true;
  if (rules.allowsPlaneswalkerCommander && isLegendary && isPlaneswalker) {
    return true;
  }
  if (/\bcan be your commander\b/i.test(card.rules)) return true;
  if (isLegendary && isBackground) return true;
  if (rules.allowsUncommonCommander && isCreature) return true;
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
  card: Pick<BuilderCard, "name" | "type" | "rules"> | undefined,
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
