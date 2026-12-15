import type { CustomCardLayout } from "@spellwake/application-contracts";
import {
  createEmptyDraftFace,
  type StudioDraftFace,
} from "../../custom-cards/studio-draft";
import { stripCardRichMarkup } from "../../custom-cards/rich-text-markup";

export interface LayoutQuickInsert {
  id: string;
  label: string;
  title: string;
  /** Returns the updated oracle text markup after inserting this layout construct. */
  apply: (currentOracleText: string) => string;
}

export interface LayoutFaceGuide {
  typePlaceholder: string;
  rulesPlaceholder: string;
  quickInserts: readonly LayoutQuickInsert[];
  starterTemplate: string | null;
}

const ROMAN_NUMERALS = ["I", "II", "III", "IV", "V", "VI"] as const;

function appendLine(current: string, line: string): string {
  const trimmed = current.trimEnd();
  if (!trimmed) return line;
  return `${trimmed}\n${line}`;
}

function prependLine(current: string, line: string): string {
  const trimmed = current.trimStart();
  if (!trimmed) return line;
  return `${line}\n${trimmed}`;
}

function nextSagaChapterRoman(currentOracleText: string): string {
  const plain = stripCardRichMarkup(currentOracleText);
  const lines = plain
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim());
  let maxIndex = -1;
  for (const line of lines) {
    const match = /^([IVX,\s]+)\s*[—–-]/i.exec(line);
    if (!match) continue;
    const tokens = (match[1] ?? "")
      .toUpperCase()
      .split(",")
      .map((part) => part.trim());
    for (const token of tokens) {
      const idx = ROMAN_NUMERALS.indexOf(token as (typeof ROMAN_NUMERALS)[number]);
      if (idx > maxIndex) maxIndex = idx;
    }
  }
  return ROMAN_NUMERALS[Math.min(maxIndex + 1, ROMAN_NUMERALS.length - 1)] ?? "IV";
}

function nextClassLevelNumber(currentOracleText: string): number {
  const plain = stripCardRichMarkup(currentOracleText);
  let maxLevel = 1;
  for (const match of plain.matchAll(/:\s*Level\s+(\d+)/gi)) {
    const parsed = Number.parseInt(match[1] ?? "1", 10);
    if (Number.isFinite(parsed) && parsed > maxLevel) {
      maxLevel = parsed;
    }
  }
  return maxLevel + 1;
}

function nextLevelerBandSnippet(currentOracleText: string): string {
  const plain = stripCardRichMarkup(currentOracleText);
  const existingBands = plain.match(/^LEVEL\s+\d+/gim)?.length ?? 0;
  if (existingBands === 0) {
    return "LEVEL 3-7\n4/4\n";
  }
  if (existingBands === 1) {
    return "LEVEL 8+\n6/6\n";
  }
  return "LEVEL 10+\n8/8\n";
}

function nextStationTierSnippet(currentOracleText: string): string {
  const plain = stripCardRichMarkup(currentOracleText);
  const existingTiers = plain.match(/^\d+\+\s*\|/gm)?.length ?? 0;
  if (existingTiers === 0) return "3+ | ";
  if (existingTiers === 1) return "8+ | ";
  return "12+ | ";
}

const SAGA_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "saga-chapter",
    label: "Chapter",
    title: "Add the next Saga chapter (I —, II —, III —)",
    apply: (current) => appendLine(current, `${nextSagaChapterRoman(current)} — `),
  },
];

const PLANESWALKER_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "pw-plus",
    label: "+1",
    title: "Add a +1 loyalty ability",
    apply: (current) => appendLine(current, "+1: "),
  },
  {
    id: "pw-zero",
    label: "0",
    title: "Add a 0 loyalty ability",
    apply: (current) => appendLine(current, "0: "),
  },
  {
    id: "pw-minus",
    label: "−2",
    title: "Add a −2 loyalty ability",
    apply: (current) => appendLine(current, "-2: "),
  },
];

const CLASS_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "class-level",
    label: "Level",
    title: "Add the next Class level divider ({cost}: Level N)",
    apply: (current) => {
      const next = nextClassLevelNumber(current);
      const cost = next === 2 ? "{1}{G}" : `{${next}}{G}`;
      return appendLine(current, `${cost}: Level ${next}\n`);
    },
  },
];

const CASE_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "case-to-solve",
    label: "To solve",
    title: "Add a Case 'To solve —' condition",
    apply: (current) => appendLine(current, "To solve — "),
  },
  {
    id: "case-solved",
    label: "Solved",
    title: "Add a Case 'Solved —' reward ability",
    apply: (current) => appendLine(current, "Solved — "),
  },
];

const LEVELER_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "leveler-up",
    label: "Level up",
    title: "Add a 'Level up {1}' activated ability at the top",
    apply: (current) => prependLine(current, "Level up {1}"),
  },
  {
    id: "leveler-band",
    label: "LEVEL band",
    title: "Add the next LEVEL range and P/T band",
    apply: (current) => appendLine(current, nextLevelerBandSnippet(current)),
  },
];

const STATION_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "station-tier",
    label: "Tier",
    title: "Add a Station charge threshold row (e.g. 3+ | Flying)",
    apply: (current) => appendLine(current, nextStationTierSnippet(current)),
  },
];

const MUTATE_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "mutate-cost",
    label: "Mutate",
    title: "Insert a Mutate header line at the top of the rules box",
    apply: (current) => prependLine(current, "Mutate {2}{G}"),
  },
];

const PLANE_QUICK_INSERTS: readonly LayoutQuickInsert[] = [
  {
    id: "plane-chaos",
    label: "Chaos",
    title: "Add a Planechase 'Whenever chaos ensues' triggered ability",
    apply: (current) => appendLine(current, "Whenever chaos ensues, "),
  },
];

const STARTER_TEMPLATES: Partial<Record<CustomCardLayout, string>> = {
  saga: "I — Create a 1/1 white Soldier creature token.\nII — Draw a card.\nIII — Creatures you control get +2/+2 until end of turn.",
  planeswalker: "+1: Draw a card.\n-2: Deal 3 damage to any target.\n-6: You get an emblem with \"Spells you cast cost {1} less to cast.\"",
  class: "When this Class enters, draw a card.\n{1}{G}: Level 2\nCreatures you control get +1/+1.\n{3}{G}: Level 3\nAt the beginning of combat on your turn, put a +1/+1 counter on target creature you control.",
  case: "When this Case enters, surveil 2.\nTo solve — You control three or more creatures.\nSolved — Creatures you control have vigilance.",
  leveler: "Level up {1}\nLEVEL 3-7\n4/4\nFirst strike\nLEVEL 8+\n6/6\nDouble strike",
  station: "Station\n3+ | Flying\n8+ | Vigilance, lifelink",
  mutate: "Mutate {2}{G}\nFlying\nWhenever this creature mutates, draw a card.",
  plane: "Whenever a player casts a spell, that player gains 1 life.\nWhenever chaos ensues, draw two cards.",
};

interface LayoutDefaultProfile {
  face0: {
    typeLine: string;
    manaCost: string | null;
    oracleText: string;
    power: string | null;
    toughness: string | null;
    loyalty: string | null;
    prototypeManaCost?: string | null;
    prototypePower?: string | null;
    prototypeToughness?: string | null;
  };
}

const LAYOUT_DEFAULT_PROFILES: Record<CustomCardLayout, LayoutDefaultProfile> = {
  normal: {
    face0: {
      typeLine: "Creature — Wizard",
      manaCost: "{1}{U}",
      oracleText: "Flying",
      power: "2",
      toughness: "1",
      loyalty: null,
    },
  },
  transform: {
    face0: {
      typeLine: "Creature — Human Wizard",
      manaCost: "{1}{U}",
      oracleText: "When this creature enters, draw a card, then transform it.",
      power: "2",
      toughness: "1",
      loyalty: null,
    },
  },
  modal_dfc: {
    face0: {
      typeLine: "Instant",
      manaCost: "{1}{U}",
      oracleText: "Draw a card.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  adventure: {
    face0: {
      typeLine: "Creature — Faerie Wizard",
      manaCost: "{2}{U}",
      oracleText: "Flying",
      power: "2",
      toughness: "2",
      loyalty: null,
    },
  },
  omen: {
    face0: {
      typeLine: "Creature — Dragon",
      manaCost: "{4}{G}",
      oracleText: "Flying, trample",
      power: "5",
      toughness: "5",
      loyalty: null,
    },
  },
  split: {
    face0: {
      typeLine: "Instant",
      manaCost: "{1}{U}",
      oracleText: "Counter target spell unless its controller pays {2}.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  room: {
    face0: {
      typeLine: "Enchantment — Room",
      manaCost: "{1}{R}",
      oracleText: "When you unlock this door, deal 2 damage to any target.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  aftermath: {
    face0: {
      typeLine: "Instant",
      manaCost: "{2}{U}",
      oracleText: "Return target nonland permanent to its owner's hand.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  flip: {
    face0: {
      typeLine: "Creature — Human Monk",
      manaCost: "{1}{G}",
      oracleText: "{T}: Add {G}. If you control four or more lands, flip this creature.",
      power: "1",
      toughness: "1",
      loyalty: null,
    },
  },
  planeswalker: {
    face0: {
      typeLine: "Legendary Planeswalker",
      manaCost: "{2}{U}{U}",
      oracleText: STARTER_TEMPLATES.planeswalker!,
      power: null,
      toughness: null,
      loyalty: "4",
    },
  },
  saga: {
    face0: {
      typeLine: "Enchantment — Saga",
      manaCost: "{2}{W}",
      oracleText: STARTER_TEMPLATES.saga!,
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  class: {
    face0: {
      typeLine: "Enchantment — Class",
      manaCost: "{1}{G}",
      oracleText: STARTER_TEMPLATES.class!,
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  case: {
    face0: {
      typeLine: "Enchantment — Case",
      manaCost: "{1}{W}",
      oracleText: STARTER_TEMPLATES.case!,
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  mutate: {
    face0: {
      typeLine: "Creature — Beast",
      manaCost: "{3}{G}",
      oracleText: STARTER_TEMPLATES.mutate!,
      power: "4",
      toughness: "4",
      loyalty: null,
    },
  },
  prototype: {
    face0: {
      typeLine: "Artifact Creature — Construct",
      manaCost: "{7}",
      oracleText: "Menace, lifelink",
      power: "7",
      toughness: "5",
      loyalty: null,
      prototypeManaCost: "{1}{B}{B}",
      prototypePower: "3",
      prototypeToughness: "3",
    },
  },
  leveler: {
    face0: {
      typeLine: "Creature — Wizard",
      manaCost: "{1}{U}",
      oracleText: STARTER_TEMPLATES.leveler!,
      power: "2",
      toughness: "1",
      loyalty: null,
    },
  },
  station: {
    face0: {
      typeLine: "Artifact — Spacecraft",
      manaCost: "{3}{W}",
      oracleText: STARTER_TEMPLATES.station!,
      power: "4",
      toughness: "4",
      loyalty: null,
    },
  },
  token: {
    face0: {
      typeLine: "Token Creature — Soldier",
      manaCost: null,
      oracleText: "Vigilance",
      power: "1",
      toughness: "1",
      loyalty: null,
    },
  },
  emblem: {
    face0: {
      typeLine: "Emblem",
      manaCost: null,
      oracleText: "Creatures you control get +1/+1 and have vigilance.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  meld: {
    face0: {
      typeLine: "Legendary Creature — Angel Horror",
      manaCost: null,
      oracleText: "Flying, first strike, vigilance, lifelink",
      power: "9",
      toughness: "10",
      loyalty: null,
    },
  },
  dungeon: {
    face0: {
      typeLine: "Dungeon",
      manaCost: null,
      oracleText: "Scry 1.\nCreate a Treasure token.\nDraw a card.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  plane: {
    face0: {
      typeLine: "Plane — Dominaria",
      manaCost: null,
      oracleText: STARTER_TEMPLATES.plane!,
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  phenomenon: {
    face0: {
      typeLine: "Phenomenon",
      manaCost: null,
      oracleText: "When you encounter this phenomenon, each player draws two cards. Then planeswalk.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  scheme: {
    face0: {
      typeLine: "Scheme",
      manaCost: null,
      oracleText: "When you set this scheme in motion, each opponent sacrifices a creature.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
  conspiracy: {
    face0: {
      typeLine: "Conspiracy",
      manaCost: null,
      oracleText: "Hidden agenda\nCreatures you control with the chosen name have haste.",
      power: null,
      toughness: null,
      loyalty: null,
    },
  },
};

const ALL_DEFAULT_TYPE_LINES = new Set(
  Object.values(LAYOUT_DEFAULT_PROFILES).map((entry) => entry.face0.typeLine),
);
const ALL_DEFAULT_ORACLE_TEXTS = new Set(
  Object.values(LAYOUT_DEFAULT_PROFILES).map((entry) => entry.face0.oracleText),
);
const ALL_DEFAULT_MANA_COSTS = new Set(
  Object.values(LAYOUT_DEFAULT_PROFILES).map((entry) => entry.face0.manaCost ?? ""),
);

/** Returns layout-aware placeholders, quick-insert toolbar helpers, and optional starter text. */
export function getLayoutFaceGuide(
  layout: CustomCardLayout,
  faceIndex: 0 | 1,
): LayoutFaceGuide {
  switch (layout) {
    case "saga":
      return {
        typePlaceholder: "Enchantment — Saga",
        rulesPlaceholder: "I — Create a 1/1 token.  II — Draw a card.  III — ...",
        quickInserts: SAGA_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.saga ?? null,
      };
    case "planeswalker":
      return {
        typePlaceholder: "Legendary Planeswalker — Name",
        rulesPlaceholder: "+1: Draw a card.  -2: Deal 3 damage.  -6: ...",
        quickInserts: PLANESWALKER_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.planeswalker ?? null,
      };
    case "class":
      return {
        typePlaceholder: "Enchantment — Class",
        rulesPlaceholder: "Level 1 effect  /  {1}{G}: Level 2  /  Level 2 effect",
        quickInserts: CLASS_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.class ?? null,
      };
    case "case":
      return {
        typePlaceholder: "Enchantment — Case",
        rulesPlaceholder: "When this Case enters...  /  To solve — ...  /  Solved — ...",
        quickInserts: CASE_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.case ?? null,
      };
    case "leveler":
      return {
        typePlaceholder: "Creature — Wizard",
        rulesPlaceholder: "Level up {1}  /  LEVEL 3-7 / 4/4 / Abilities  /  LEVEL 8+ / 6/6",
        quickInserts: LEVELER_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.leveler ?? null,
      };
    case "station":
      return {
        typePlaceholder: "Artifact — Spacecraft",
        rulesPlaceholder: "Station  /  3+ | Flying  /  8+ | Vigilance",
        quickInserts: STATION_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.station ?? null,
      };
    case "mutate":
      return {
        typePlaceholder: "Creature — Beast",
        rulesPlaceholder: "Mutate {2}{G}  /  Whenever this creature mutates, ...",
        quickInserts: MUTATE_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.mutate ?? null,
      };
    case "prototype":
      return {
        typePlaceholder: "Artifact Creature — Construct",
        rulesPlaceholder: "Menace, lifelink (Prototype cost & P/T go in the fields above)",
        quickInserts: [],
        starterTemplate: null,
      };
    case "adventure":
      return faceIndex === 1
        ? {
            typePlaceholder: "Instant — Adventure",
            rulesPlaceholder: "Adventure spell effect (exiles on a creature adventure)",
            quickInserts: [],
            starterTemplate: null,
          }
        : {
            typePlaceholder: "Creature — Faerie",
            rulesPlaceholder: "Flying, vigilance",
            quickInserts: [],
            starterTemplate: null,
          };
    case "omen":
      return faceIndex === 1
        ? {
            typePlaceholder: "Sorcery — Omen",
            rulesPlaceholder: "Omen spell effect (shuffles into library when cast)",
            quickInserts: [],
            starterTemplate: null,
          }
        : {
            typePlaceholder: "Creature — Dragon",
            rulesPlaceholder: "Flying, trample",
            quickInserts: [],
            starterTemplate: null,
          };
    case "split":
      return {
        typePlaceholder: "Instant",
        rulesPlaceholder: faceIndex === 0 ? "Left half spell text" : "Right half spell text",
        quickInserts: [],
        starterTemplate: null,
      };
    case "room":
      return {
        typePlaceholder: "Enchantment — Room",
        rulesPlaceholder:
          faceIndex === 0
            ? "When you unlock this door, ..."
            : "When you unlock this door, ...",
        quickInserts: [],
        starterTemplate: null,
      };
    case "aftermath":
      return faceIndex === 1
        ? {
            typePlaceholder: "Sorcery",
            rulesPlaceholder: "Aftermath (Cast this spell only from your graveyard...)",
            quickInserts: [],
            starterTemplate: "Aftermath\nDraw two cards.",
          }
        : {
            typePlaceholder: "Instant",
            rulesPlaceholder: "Top half spell text",
            quickInserts: [],
            starterTemplate: null,
          };
    case "flip":
      return faceIndex === 1
        ? {
            typePlaceholder: "Legendary Creature — Spirit",
            rulesPlaceholder: "Flipped creature abilities",
            quickInserts: [],
            starterTemplate: null,
          }
        : {
            typePlaceholder: "Creature — Human Monk",
            rulesPlaceholder: "Condition that flips this creature",
            quickInserts: [],
            starterTemplate: null,
          };
    case "plane":
      return {
        typePlaceholder: "Plane — Plane Name",
        rulesPlaceholder: "Static plane effect  /  Whenever chaos ensues, ...",
        quickInserts: PLANE_QUICK_INSERTS,
        starterTemplate: STARTER_TEMPLATES.plane ?? null,
      };
    case "phenomenon":
      return {
        typePlaceholder: "Phenomenon",
        rulesPlaceholder: "When you encounter this phenomenon, ...",
        quickInserts: [],
        starterTemplate: null,
      };
    case "scheme":
      return {
        typePlaceholder: "Scheme",
        rulesPlaceholder: "When you set this scheme in motion, ...",
        quickInserts: [],
        starterTemplate: null,
      };
    case "conspiracy":
      return {
        typePlaceholder: "Conspiracy",
        rulesPlaceholder: "Hidden agenda  /  Start the game with this conspiracy face down...",
        quickInserts: [],
        starterTemplate: null,
      };
    case "emblem":
      return {
        typePlaceholder: "Emblem",
        rulesPlaceholder: "Creatures you control get +1/+1.",
        quickInserts: [],
        starterTemplate: null,
      };
    case "token":
      return {
        typePlaceholder: "Token Creature — Soldier",
        rulesPlaceholder: "Vigilance",
        quickInserts: [],
        starterTemplate: null,
      };
    case "dungeon":
      return {
        typePlaceholder: "Dungeon",
        rulesPlaceholder: "Room 1 effect  /  Room 2 effect  /  Final room effect",
        quickInserts: [],
        starterTemplate: null,
      };
    default:
      return {
        typePlaceholder: "Creature — Drake",
        rulesPlaceholder: "Flying, vigilance",
        quickInserts: [],
        starterTemplate: null,
      };
  }
}

const DEFAULT_SECOND_FACE_NAMES = new Set([
  "Adventure Spell",
  "Omen Spell",
  "Right Half",
  "Right Door",
  "Aftermath Half",
  "Flipped Form",
  "Back Face",
]);

/** True when a second face still has an untouched default name from another two-face layout. */
export function isDefaultSecondFace(face: StudioDraftFace | undefined): boolean {
  if (!face) return true;
  const name = face.name.trim();
  return !name || DEFAULT_SECOND_FACE_NAMES.has(name);
}

/** Creates a layout-appropriate default second face when switching to any two-face layout. */
export function createDefaultSecondFace(layout: CustomCardLayout): StudioDraftFace {
  switch (layout) {
    case "adventure":
      return {
        ...createEmptyDraftFace("Adventure Spell"),
        manaCost: "{1}{U}",
        typeLine: "Instant — Adventure",
        oracleText: "Draw a card.",
        power: null,
        toughness: null,
      };
    case "omen":
      return {
        ...createEmptyDraftFace("Omen Spell"),
        manaCost: "{1}{G}",
        typeLine: "Sorcery — Omen",
        oracleText: "Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
        power: null,
        toughness: null,
      };
    case "split":
      return {
        ...createEmptyDraftFace("Right Half"),
        manaCost: "{1}{R}",
        typeLine: "Instant",
        oracleText: "Deal 2 damage to any target.",
        power: null,
        toughness: null,
      };
    case "room":
      return {
        ...createEmptyDraftFace("Right Door"),
        manaCost: "{3}{U}",
        typeLine: "Enchantment — Room",
        oracleText: "When you unlock this door, draw two cards.",
        power: null,
        toughness: null,
      };
    case "aftermath":
      return {
        ...createEmptyDraftFace("Aftermath Half"),
        manaCost: "{2}{U}",
        typeLine: "Sorcery",
        oracleText: "Aftermath\nDraw two cards.",
        power: null,
        toughness: null,
      };
    case "flip":
      return {
        ...createEmptyDraftFace("Flipped Form"),
        manaCost: null,
        typeLine: "Legendary Creature — Wizard",
        oracleText: "Flying",
        power: "3",
        toughness: "3",
      };
    case "modal_dfc":
      return {
        ...createEmptyDraftFace("Back Face"),
        manaCost: null,
        typeLine: "Land",
        oracleText: "{T}: Add {U}.",
        power: null,
        toughness: null,
      };
    default:
      return {
        ...createEmptyDraftFace("Back Face"),
        manaCost: null,
        typeLine: "Creature — Wizard",
        oracleText: "Flying",
        power: "3",
        toughness: "3",
      };
  }
}

/**
 * Returns the upright preview rotation (degrees clockwise) for a custom card layout
 * and active face so landscape, aftermath, and flipped halves display readably.
 */
export function getPreviewRotation(
  layout: CustomCardLayout,
  faceIndex: 0 | 1,
  typeLine = "",
): 0 | 90 | 180 | 270 {
  if (
    layout === "plane" ||
    layout === "phenomenon" ||
    layout === "room" ||
    layout === "split" ||
    typeLine.toLowerCase().includes("battle")
  ) {
    return 90;
  }
  if (layout === "aftermath" && faceIndex === 1) {
    return 270;
  }
  if (layout === "flip" && faceIndex === 1) {
    return 180;
  }
  return 0;
}

/**
 * Non-destructively updates Face 1 fields that are still untouched defaults when switching
 * layouts, so users immediately see an authentic skeleton without losing any custom edits.
 */
export function applyLayoutDefaultsToFace0(
  face: StudioDraftFace,
  nextLayout: CustomCardLayout,
): StudioDraftFace {
  const target = LAYOUT_DEFAULT_PROFILES[nextLayout].face0;
  const plainOracle = stripCardRichMarkup(face.oracleText).trim();
  const typeIsDefault = !face.typeLine.trim() || ALL_DEFAULT_TYPE_LINES.has(face.typeLine.trim());
  const oracleIsDefault = !plainOracle || ALL_DEFAULT_ORACLE_TEXTS.has(plainOracle);
  const manaIsDefault = !face.manaCost?.trim() || ALL_DEFAULT_MANA_COSTS.has(face.manaCost.trim());

  const next: StudioDraftFace = { ...face };
  if (typeIsDefault) {
    next.typeLine = target.typeLine;
  }
  if (oracleIsDefault) {
    next.oracleText = target.oracleText;
  }
  if (manaIsDefault) {
    next.manaCost = target.manaCost;
  }
  if (nextLayout === "planeswalker") {
    if (!next.loyalty?.trim()) next.loyalty = target.loyalty ?? "4";
    if (!next.typeLine.toLowerCase().includes("creature")) {
      next.power = null;
      next.toughness = null;
    }
  } else if (typeIsDefault) {
    next.power = target.power;
    next.toughness = target.toughness;
    next.loyalty = target.loyalty;
  }
  if (nextLayout === "prototype") {
    if (!next.prototypeManaCost?.trim() && target.prototypeManaCost) {
      next.prototypeManaCost = target.prototypeManaCost;
    }
    if (!next.prototypePower?.trim() && target.prototypePower) {
      next.prototypePower = target.prototypePower;
    }
    if (!next.prototypeToughness?.trim() && target.prototypeToughness) {
      next.prototypeToughness = target.prototypeToughness;
    }
  }
  return next;
}
