import {
  FOIL_FINISH_SPECS,
  parseCardTreatment,
  type CardBorderColor,
} from "../cosmetics/card-foils";
import { lookupFormatLegality } from "../data/card-metadata-adapter";
import { matchesScryfallQuery, parseScryfallQuery } from "./scryfall-query";

/**
 * The owned card collection, as the Cards screen reads it from either the
 * account or the local preview. A source says only what it knows: anything it
 * cannot read is null, and a filter or sort that needs it is not offered.
 */

export type CardColor = "W" | "U" | "B" | "R" | "G";
export const CARD_COLORS: readonly CardColor[] = ["W", "U", "B", "R", "G"];
export const COLOR_NAMES: Record<CardColor, string> = {
  W: "White",
  U: "Blue",
  B: "Black",
  R: "Red",
  G: "Green",
};
export type Rarity = "common" | "uncommon" | "rare" | "mythic" | "special" | "bonus";
export const RARITIES: readonly Rarity[] = [
  "common",
  "uncommon",
  "rare",
  "mythic",
  "special",
  "bonus",
];
export const RARITY_NAMES: Record<Rarity, string> = {
  common: "Common",
  uncommon: "Uncommon",
  rare: "Rare",
  mythic: "Mythic",
  special: "Special",
  bonus: "Bonus",
};
/** The card types the filter offers, in the approved order. */
export const CARD_TYPES = [
  "Instant",
  "Creature",
  "Artifact",
  "Enchantment",
  "Land",
  "Planeswalker",
  "Sorcery",
  "Battle",
  "Kindred",
] as const;

/**
 * Exact 18 Spellwake WebGL2 card foil treatments (`apps/play/src/cosmetics/card-foils.ts`
 * & `CardFinish` in `services/application/src/sealed_products.rs`) plus Any finish.
 */
export type CardFinishFilter =
  | "any"
  | "nonfoil"
  | "traditional"
  | "etched"
  | "galaxy"
  | "surge"
  | "fractured"
  | "halo"
  | "gilded"
  | "neon_ink"
  | "pattern_foil"
  | "double_rainbow"
  | "confetti"
  | "oil_slick"
  | "textured"
  | "raised_foil"
  | "ripple"
  | "first_place"
  | "silver_scroll";

export const CARD_FINISH_LABELS: Record<CardFinishFilter, string> = {
  any: "Any finish",
  nonfoil: "Nonfoil",
  traditional: "Traditional Foil",
  etched: "Etched Foil",
  galaxy: "Galaxy Foil",
  surge: "Surge Foil",
  fractured: "Fractured Foil",
  halo: "Halo Foil",
  gilded: "Gilded Foil",
  neon_ink: "Neon Ink Foil",
  pattern_foil: "Pattern Foil",
  double_rainbow: "Double Rainbow (Serialized)",
  confetti: "Confetti Foil",
  oil_slick: "Oil Slick Raised Foil",
  textured: "Textured Foil",
  raised_foil: "Raised Foil",
  ripple: "Ripple Foil",
  first_place: "First-Place Gold Foil",
  silver_scroll: "Silver Scroll Foil",
};

export const CARD_FINISHES = Object.keys(
  CARD_FINISH_LABELS,
) as CardFinishFilter[];

/** Match a printing's display or raw finish string against a `CardFinishFilter`. */
export function matchesCardFinish(
  printingFinish: string,
  filter: CardFinishFilter,
): boolean {
  if (filter === "any") return true;
  const normalized = printingFinish
    .trim()
    .toLowerCase()
    .replace(/[\s-]+/g, "_");
  if (filter === "nonfoil") {
    return (
      normalized === "" ||
      normalized === "nonfoil" ||
      normalized === "non_foil" ||
      (!normalized.includes("foil") && !normalized.includes("etched"))
    );
  }
  if (filter === "traditional") {
    return (
      normalized === "foil" ||
      normalized === "traditional" ||
      normalized === "traditional_foil" ||
      normalized.endsWith("_traditional_foil") ||
      normalized.includes("·_foil") ||
      normalized.includes("·_traditional_foil")
    );
  }
  return (
    normalized === filter ||
    normalized.includes(filter) ||
    normalized.replace(/_/g, " ").includes(filter.replace(/_/g, " "))
  );
}

/** One owned printing of a card: where it is from, its finish and how many copies. */
export type OwnedPrinting = {
  id: string;
  /** Optional alternate printing / flavor name (Godzilla reskin or Universes Within title). */
  flavorName?: string | null;
  /** The set's code, such as "M11", or null when the catalogue has none. */
  setCode: string | null;
  setName: string;
  /** Collector number, or null when unknown. */
  number: string | null;
  /** Shown as written, such as "Nonfoil" or "Foil". */
  finish: string;
  rarity: Rarity | null;
  copies: number;
  /** The printed face, or null where no artwork is available. */
  faceUrl: string | null;
  /** The other face of a two-faced printing. */
  backUrl: string | null;
  /** Optional Scryfall / MTGJSON promoTypes (e.g. "neoninkpink", "manafoil", "serialized"). */
  promoTypes?: readonly string[] | null;
  /** Optional serialized stamp plaque (e.g. "042 / 500"). */
  serialNumber?: string | null;
  /** Optional frame border color ("black", "white", "silver", "gold", "borderless"). */
  borderColor?: CardBorderColor | null;
  /** True for square-corner printings such as Collector's Edition (CED/CEI). */
  squareCorners?: boolean;
  /** Optional MTG card layout ("normal", "flip", "split", "aftermath", "planar", "battle", etc.). */
  layout?: string | null;
  /** True when this printing belongs to Universes Beyond. */
  isUniversesBeyond?: boolean;
  /** True when this printing is one of the 6 canonical unlimited basic land printings. */
  isUnlimitedBasic?: boolean;
};

/** One card of the collection, with every printing owned of it. */
export type OwnedCard = {
  /** The card's identity. Two cards with one name stay apart. */
  id: string;
  name: string;
  /** Copies owned across every printing. */
  copies: number;
  /** True when any printing of this card is a canonical unlimited basic land. */
  isUnlimitedBasic?: boolean;
  /** Most copies first. */
  printings: readonly OwnedPrinting[];
  /** The type line, or null when unknown. */
  type: string | null;
  /** Rules text, used by search only. Printed text stays part of the card image. */
  rules: string | null;
  manaValue: number | null;
  colors: readonly CardColor[] | null;
  identity: readonly CardColor[] | null;
  /** Legality by lower-case format name, or null when unknown. */
  legality: Readonly<Record<string, string>> | null;
  /** Parsed mana symbols (e.g. ["1", "W"]) when known. */
  cost?: readonly string[];
  power?: string | null;
  toughness?: string | null;
  isGameChanger?: boolean;
  isUniversesBeyond?: boolean;
};

/** Which filters and sorts a source can honour. */
export type CardFacets = {
  /** Format names to filter by, or null when legality is unknown. */
  formats: readonly string[] | null;
  color: boolean;
  type: boolean;
  rarity: boolean;
  manaValue: boolean;
  finish?: boolean;
  universesBeyond?: boolean;
};

/** Why a source has no collection to give. Loading shows the neutral loading state. */
export type CardsGap =
  "loading" | "signed-out" | "unregistered" | "unavailable";
export type CardsSource =
  | { status: CardsGap }
  | {
      status: "ready";
      /** What has been read so far. More may still be arriving. */
      cards: readonly OwnedCard[];
      facets: CardFacets;
      /** True while further pages are being read. */
      isAppending: boolean;
      /** A read that failed after its retries, said once as a toast. */
      failure: string | null;
      /** True when the first read failed, so the collection is not known to be empty. */
      isUnread: boolean;
    };

export type SortKey =
  | "name-asc"
  | "name-desc"
  | "mana-asc"
  | "mana-desc"
  | "set-asc"
  | "set-desc"
  | "owned-desc"
  | "owned-asc";
export const SORTS: readonly { key: SortKey; label: string }[] = [
  { key: "name-asc", label: "Name A–Z" },
  { key: "name-desc", label: "Name Z–A" },
  { key: "mana-asc", label: "Mana value low–high" },
  { key: "mana-desc", label: "Mana value high–low" },
  { key: "set-asc", label: "Set A–Z" },
  { key: "set-desc", label: "Set Z–A" },
  { key: "owned-desc", label: "Owned most–least" },
  { key: "owned-asc", label: "Owned least–most" },
];

/** Everything that narrows or orders the gallery. Blank values restrict nothing. */
export type CardQuery = {
  search: string;
  format: string | null;
  sets: readonly string[];
  colorMode: "color" | "identity";
  colors: readonly CardColor[];
  colorless: boolean;
  types: readonly string[];
  rarities: readonly Rarity[];
  manaMin: number | null;
  manaMax: number | null;
  finish: CardFinishFilter;
  /** True by default (Universes Beyond shown); flip false to hide UB cards. */
  includeUniversesBeyond: boolean;
  sort: SortKey;
};
export const NEUTRAL_QUERY: CardQuery = {
  search: "",
  format: null,
  sets: [],
  colorMode: "color",
  colors: [],
  colorless: false,
  types: [],
  rarities: [],
  manaMin: null,
  manaMax: null,
  finish: "any",
  includeUniversesBeyond: true,
  sort: "name-asc",
};

/** A gallery entry: the card and the owned printing that represents it here. */
export type CardMatch = { card: OwnedCard; printing: OwnedPrinting };

/** The key a set is filtered by: its code where it has one, else its name. */
export const setKey = (printing: OwnedPrinting): string =>
  printing.setCode ?? printing.setName;
/** "M11 · 146", or as much of it as is known. */
export const printingLabel = (printing: OwnedPrinting): string =>
  [printing.setCode ?? printing.setName, printing.number]
    .filter(Boolean)
    .join(" · ");
/** A catalogue finish as written for people across all 18 WebGL2 foil treatments. */
export const finishLabel = (finish: string): string => {
  const norm = finish.trim().toLowerCase();
  if (!norm) return "Nonfoil";
  if (norm === "nonfoil" || norm === "non-foil") return "Nonfoil";
  if (norm === "foil" || norm === "traditional") return "Traditional Foil";
  const parsed = parseCardTreatment(norm);
  if (parsed.finish !== "nonfoil") return FOIL_FINISH_SPECS[parsed.finish].label;
  return finish.charAt(0).toUpperCase() + finish.slice(1);
};
export const copiesLabel = (copies: number): string =>
  `${copies} ${copies === 1 ? "copy" : "copies"}`;

/** How many separate restrictions apply, counted the way the Filters button shows it. */
export function activeFilterCount(
  query: Pick<
    CardQuery,
    | "format"
    | "sets"
    | "colors"
    | "colorless"
    | "types"
    | "rarities"
    | "manaMin"
    | "manaMax"
    | "finish"
    | "includeUniversesBeyond"
  >,
): number {
  return (
    (query.format ? 1 : 0) +
    query.sets.length +
    query.colors.length +
    (query.colorless ? 1 : 0) +
    query.types.length +
    query.rarities.length +
    (query.manaMin !== null || query.manaMax !== null ? 1 : 0) +
    (query.finish !== "any" ? 1 : 0) +
    (!query.includeUniversesBeyond ? 1 : 0)
  );
}

/** Shared card-level facet filter target (Collection, Market Listings, Predictions). */
export type CardFacetTarget = {
  type: string | null;
  manaValue: number | null;
  colors: readonly CardColor[] | null;
  identity: readonly CardColor[] | null;
  legality: Readonly<Record<string, string>> | null;
  rarity?: Rarity | null;
  finish?: string | null;
  isUniversesBeyond?: boolean | null;
};

export type CardFilterChipItem = {
  key: string;
  label: string;
  manaSymbol?: CardColor | "C";
  remove: () => void;
};

/** Build active filter chips for the shared card filter facets. */
export function buildCardFilterChips(
  query: Omit<CardQuery, "sort" | "search">,
  sets: readonly { key: string; name: string; code: string | null }[],
  update: (next: Partial<Omit<CardQuery, "sort" | "search">>) => void,
): CardFilterChipItem[] {
  return [
    ...(!query.includeUniversesBeyond
      ? [
          {
            key: "ub",
            label: "No Universes Beyond",
            remove: () => update({ includeUniversesBeyond: true }),
          },
        ]
      : []),
    ...(query.format
      ? [
          {
            key: "format",
            label: query.format,
            remove: () => update({ format: null }),
          },
        ]
      : []),
    ...query.sets.map((key) => ({
      key: `set-${key}`,
      label: sets.find((set) => set.key === key)?.code ?? key,
      remove: () =>
        update({ sets: query.sets.filter((value) => value !== key) }),
    })),
    ...query.colors.map((color: CardColor) => ({
      key: `color-${color}`,
      label: COLOR_NAMES[color],
      manaSymbol: color,
      remove: () =>
        update({ colors: query.colors.filter((value) => value !== color) }),
    })),
    ...(query.colorless
      ? [
          {
            key: "colorless",
            label: "Colorless",
            manaSymbol: "C" as const,
            remove: () => update({ colorless: false }),
          },
        ]
      : []),
    ...query.types.map((type) => ({
      key: `type-${type}`,
      label: type,
      remove: () =>
        update({ types: query.types.filter((value) => value !== type) }),
    })),
    ...query.rarities.map((rarity: Rarity) => ({
      key: `rarity-${rarity}`,
      label: RARITY_NAMES[rarity],
      remove: () =>
        update({
          rarities: query.rarities.filter((value) => value !== rarity),
        }),
    })),
    ...(query.manaMin !== null || query.manaMax !== null
      ? [
          {
            key: "mana",
            label: `MV ${query.manaMin ?? "0"}–${query.manaMax ?? "any"}`,
            remove: () => update({ manaMin: null, manaMax: null }),
          },
        ]
      : []),
    ...(query.finish !== "any"
      ? [
          {
            key: "finish",
            label: CARD_FINISH_LABELS[query.finish],
            remove: () => update({ finish: "any" }),
          },
        ]
      : []),
  ];
}

const typeMatches = (
  card: Pick<CardFacetTarget, "type">,
  types: readonly string[],
): boolean =>
  types.length === 0 ||
  (card.type !== null &&
    types.some((type) =>
      card.type
        ?.toLowerCase()
        .split(/[\s—-]+/)
        .includes(type.toLowerCase()),
    ));

function colorMatches(
  card: Pick<CardFacetTarget, "colors" | "identity">,
  query: Pick<CardQuery, "colors" | "colorless" | "colorMode">,
): boolean {
  if (query.colors.length === 0 && !query.colorless) return true;
  const colors = query.colorMode === "color" ? card.colors : card.identity;
  if (colors === null) return false;
  return (
    (query.colorless && colors.length === 0) ||
    query.colors.some((color) => colors.includes(color))
  );
}

function manaMatches(
  card: Pick<CardFacetTarget, "manaValue">,
  query: Pick<CardQuery, "manaMin" | "manaMax">,
): boolean {
  if (query.manaMin === null && query.manaMax === null) return true;
  if (card.manaValue === null) return false;
  return (
    (query.manaMin === null || card.manaValue >= query.manaMin) &&
    (query.manaMax === null || card.manaValue <= query.manaMax)
  );
}

/**
 * Shared single-printing card facet matcher used by Market Listings and Predictions.
 */
export function cardMatchesFacets(
  card: CardFacetTarget,
  query: Omit<CardQuery, "sort" | "search" | "sets">,
): boolean {
  if (!query.includeUniversesBeyond && card.isUniversesBeyond === true) {
    return false;
  }
  if (query.format) {
    if (lookupFormatLegality(card.legality, query.format) !== "legal") {
      return false;
    }
  }
  if (
    !colorMatches(card, query) ||
    !typeMatches(card, query.types) ||
    !manaMatches(card, query)
  ) {
    return false;
  }
  if (
    query.rarities.length > 0 &&
    !(card.rarity != null && query.rarities.includes(card.rarity))
  ) {
    return false;
  }
  if (
    query.finish !== "any" &&
    !(card.finish != null && matchesCardFinish(card.finish, query.finish))
  ) {
    return false;
  }
  return true;
}

/**
 * The cards that match, each with the owned printing that represents it.
 * Facets combine with AND and the choices within one facet with OR. Set,
 * rarity, finish, and Universes Beyond must hold for the same owned printing,
 * which then represents the card; otherwise the printing with the most copies does.
 */
export function matchCards(
  cards: readonly OwnedCard[],
  query: CardQuery,
): CardMatch[] {
  const scryfallAst = parseScryfallQuery(query.search);
  const matches = cards.flatMap((card): CardMatch[] => {
    if (query.format) {
      if (lookupFormatLegality(card.legality, query.format) !== "legal") {
        return [];
      }
    }
    if (
      !colorMatches(card, query) ||
      !typeMatches(card, query.types) ||
      !manaMatches(card, query)
    )
      return [];
    const printing = card.printings.find(
      (candidate) =>
        (query.includeUniversesBeyond ||
          (candidate.isUniversesBeyond ?? card.isUniversesBeyond) !== true) &&
        matchesScryfallQuery(scryfallAst, card, candidate) &&
        (query.sets.length === 0 || query.sets.includes(setKey(candidate))) &&
        (query.rarities.length === 0 ||
          (candidate.rarity !== null &&
            query.rarities.includes(candidate.rarity))) &&
        matchesCardFinish(candidate.finish, query.finish),
    );
    return printing ? [{ card, printing }] : [];
  });
  return sortMatches(matches, query.sort);
}

const byName = (a: CardMatch, b: CardMatch): number =>
  a.card.name.localeCompare(b.card.name) || a.card.id.localeCompare(b.card.id);

function sortMatches(matches: CardMatch[], sort: SortKey): CardMatch[] {
  const direction = sort.endsWith("-desc") ? -1 : 1;
  const compare = (a: CardMatch, b: CardMatch): number => {
    switch (sort) {
      case "name-asc":
      case "name-desc":
        return direction * byName(a, b);
      case "mana-asc":
      case "mana-desc": {
        // Unknown mana values sort last either way.
        const x = a.card.manaValue;
        const y = b.card.manaValue;
        if (x === null || y === null)
          return x === y ? byName(a, b) : x === null ? 1 : -1;
        return direction * (x - y) || byName(a, b);
      }
      case "set-asc":
      case "set-desc":
        return (
          direction * a.printing.setName.localeCompare(b.printing.setName) ||
          byName(a, b)
        );
      case "owned-desc":
      case "owned-asc":
        return direction * (a.card.copies - b.card.copies) || byName(a, b);
    }
  };
  return [...matches].sort(compare);
}

/** The owned sets, each once, by name, for the set filter. */
export function ownedSets(
  cards: readonly OwnedCard[],
): { key: string; name: string; code: string | null }[] {
  const sets = new Map<
    string,
    { key: string; name: string; code: string | null }
  >();
  for (const card of cards)
    for (const printing of card.printings)
      sets.set(setKey(printing), {
        key: setKey(printing),
        name: printing.setName,
        code: printing.setCode,
      });
  return [...sets.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** Printings in the order the inspector lists them: most copies first. */
export function orderPrintings(
  printings: readonly OwnedPrinting[],
): OwnedPrinting[] {
  return [...printings].sort(
    (a, b) =>
      Number(Boolean(b.isUnlimitedBasic)) -
        Number(Boolean(a.isUnlimitedBasic)) ||
      b.copies - a.copies ||
      printingLabel(a).localeCompare(printingLabel(b)) ||
      a.finish.localeCompare(b.finish),
  );
}

/**
 * Count copies of this Oracle card owned across printings other than `currentPrintingId`.
 * Reflects Spellwake's paper-true legality rule: any owned printing satisfies format legality.
 */
export function otherPrintingsOwned(
  card: OwnedCard,
  currentPrintingId: string,
): { copies: number; printingCount: number } {
  let copies = 0;
  let printingCount = 0;
  for (const printing of card.printings) {
    if (printing.id === currentPrintingId || printing.copies <= 0) continue;
    copies += printing.copies;
    printingCount += 1;
  }
  return { copies, printingCount };
}

/** Terse note surfaced when copies of the same card are owned in alternate printings. */
export function otherPrintingLabel(
  card: OwnedCard,
  currentPrintingId: string,
): string | null {
  const { copies, printingCount } = otherPrintingsOwned(
    card,
    currentPrintingId,
  );
  if (copies <= 0 || printingCount <= 0) return null;
  return printingCount === 1
    ? `Also own ${copies} in another printing`
    : `Also own ${copies} in ${printingCount} other printings`;
}
