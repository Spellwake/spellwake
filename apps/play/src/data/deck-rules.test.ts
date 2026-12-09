import { describe, expect, test } from "bun:test";
import type { BuilderCard } from "./builder-catalogue";
import type { DeckLine } from "./deck-draft";
import {
  canBeCommander,
  canPairAsCommanders,
  copyLimitBlockReason,
  copyLimitForCard,
  evaluateDeckLegality,
  evaluateRoleAssignment,
  formatRulesFor,
  isCardLegalInFormat,
} from "./deck-rules";

const makeCard = (overrides: Partial<BuilderCard> = {}): BuilderCard => ({
  name: "Lightning Bolt",
  faceUrl: "https://example.com/face.jpg",
  artUrl: "https://example.com/art.jpg",
  cost: ["R"],
  manaValue: 1,
  type: "Instant",
  rules: "Lightning Bolt deals 3 damage to any target.",
  artist: "Christopher Rush",
  colors: ["R"],
  legality: {
    commander: "legal",
    modern: "legal",
    standard: "not_legal",
    vintage: "legal",
  },
  printing: null,
  ...overrides,
});

const line = (
  id: string,
  name: string,
  quantity: string,
  section: DeckLine["section"] = "main",
): DeckLine => ({ id, name, quantity, section });

describe("deck-rules copy limits", () => {
  test("singleton formats cap ordinary cards at 1 and constructed formats at 4", () => {
    const bolt = makeCard();
    expect(copyLimitForCard(bolt, "Commander")).toBe(1);
    expect(copyLimitForCard(bolt, "Canadian Highlander")).toBe(1);
    expect(copyLimitForCard(bolt, "Standard")).toBe(4);
    expect(copyLimitForCard(bolt, "Modern")).toBe(4);
  });

  test("basic lands and any-number oracle text allow unlimited copies", () => {
    const island = makeCard({
      name: "Island",
      type: "Basic Land — Island",
      rules: "({T}: Add {U}.)",
    });
    const rats = makeCard({
      name: "Relentless Rats",
      type: "Creature — Rat",
      rules:
        "Relentless Rats gets +1/+1 for each other creature on the battlefield named Relentless Rats.\nA deck can have any number of cards named Relentless Rats.",
    });
    expect(copyLimitForCard(island, "Commander")).toBe(Infinity);
    expect(copyLimitForCard(rats, "Commander")).toBe(Infinity);
    expect(
      copyLimitBlockReason([line("1", "Relentless Rats", "35")], "Relentless Rats", rats, "Commander"),
    ).toBeNull();
  });

  test("explicit oracle copy caps like Seven Dwarves and Nazgul are honored", () => {
    const dwarves = makeCard({
      name: "Seven Dwarves",
      type: "Creature — Dwarf",
      rules: "A deck can have up to seven cards named Seven Dwarves.",
    });
    const nazgul = makeCard({
      name: "Nazgul",
      type: "Creature — Wraith Knight",
      rules: "A deck can have up to nine cards named Nazgul.",
    });
    expect(copyLimitForCard(dwarves, "Commander")).toBe(7);
    expect(copyLimitForCard(nazgul, "Commander")).toBe(9);
    expect(
      copyLimitBlockReason([line("1", "Seven Dwarves", "7")], "Seven Dwarves", dwarves, "Commander"),
    ).toBe("Up to 7 copies allowed.");
  });

  test("Vintage restricted cards cap at 1", () => {
    const lotus = makeCard({
      name: "Black Lotus",
      type: "Artifact",
      rules: "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
      legality: { vintage: "restricted", commander: "banned" },
    });
    expect(copyLimitForCard(lotus, "Vintage")).toBe(1);
    expect(isCardLegalInFormat(lotus, "Vintage")).toBe(true);
    expect(isCardLegalInFormat(lotus, "Commander")).toBe(false);
    expect(
      copyLimitBlockReason([line("1", "Black Lotus", "1")], "Black Lotus", lotus, "Vintage"),
    ).toBe("Restricted to 1 copy in Vintage.");
  });
});

describe("deck-rules commander, partner, and companion", () => {
  test("pairs Partner, Choose a Background, and Companion cleanly", () => {
    const thrasios = makeCard({
      name: "Thrasios, Triton Hero",
      type: "Legendary Creature — Merfolk Wizard",
      rules: "Partner (You can have two commanders if both have partner.)",
    });
    const tymna = makeCard({
      name: "Tymna the Weaver",
      type: "Legendary Creature — Human Cleric",
      rules: "Lifelink\nPartner (You can have two commanders if both have partner.)",
    });
    const background = makeCard({
      name: "Raised by Giants",
      type: "Legendary Enchantment — Background",
      rules: "Commander creatures you own have base power and toughness 10/10.",
    });
    const bgCommander = makeCard({
      name: "Wilson, Refined Grizzly",
      type: "Legendary Creature — Bear Warrior",
      rules: "Choose a Background",
    });
    const lurrus = makeCard({
      name: "Lurrus of the Dream-Den",
      type: "Legendary Creature — Cat Nightmare",
      rules: "Companion — Each permanent card in your starting deck has mana value 2 or less.",
    });

    expect(canPairAsCommanders(thrasios, tymna)).toBe(true);
    expect(canPairAsCommanders(bgCommander, background)).toBe(true);
    expect(canPairAsCommanders(thrasios, background)).toBe(false);

    const lookup = (name: string) =>
      [thrasios, tymna, background, bgCommander, lurrus].find(
        (c) => c.name === name,
      );

    const partnerDecision = evaluateRoleAssignment(
      tymna,
      "Commander",
      [line("c1", thrasios.name, "1", "commander")],
      lookup,
    );
    expect(partnerDecision).toEqual({
      role: "commander",
      label: "Set as Partner Commander",
      block: null,
    });

    const companionDecision = evaluateRoleAssignment(
      lurrus,
      "Modern",
      [],
      lookup,
    );
    expect(companionDecision).toEqual({
      role: "companion",
      label: "Set as Companion",
      block: null,
    });
  });

  test("enforces Tiny Leaders Reborn (tlr) 50-card singleton, <=10 sideboard, and MV <= 3 rules", () => {
    const rules = formatRulesFor("Tiny Leaders Reborn");
    expect(rules).toMatchObject({
      scryfallKey: "tlr",
      defaultCopyLimit: 1,
      allowsCommander: true,
      allowsPlaneswalkerCommander: true,
      maxManaValue: 3,
    });

    const geist = makeCard({
      name: "Geist of Saint Traft",
      type: "Legendary Creature — Spirit Cleric",
      manaValue: 3,
      colors: ["W", "U"],
      colorIdentity: ["W", "U"],
      legality: { tlr: "legal" },
    });
    const jace = makeCard({
      name: "Jace, the Mind Sculptor",
      type: "Legendary Planeswalker — Jace",
      manaValue: 4,
      colors: ["U"],
      colorIdentity: ["U"],
      legality: { tlr: "not_legal" },
    });
    const island = makeCard({
      name: "Island",
      type: "Basic Land — Island",
      manaValue: 0,
      colors: [],
      colorIdentity: ["U"],
      legality: { tlr: "legal" },
    });
    const wrath = makeCard({
      name: "Day of Judgment",
      type: "Sorcery",
      manaValue: 4,
      colors: ["W"],
      colorIdentity: ["W"],
      legality: { tlr: "legal" },
    });

    expect(canBeCommander(geist, "Tiny Leaders Reborn")).toBe(true);
    expect(canBeCommander(jace, "Tiny Leaders Reborn")).toBe(false);

    const lookup = (name: string) =>
      [geist, jace, island, wrath].find((c) => c.name === name);

    const validReport = evaluateDeckLegality({
      entries: [
        line("c1", geist.name, "1", "commander"),
        line("m1", island.name, "49", "main"),
        line("s1", island.name, "10", "sideboard"),
      ],
      formatName: "Tiny Leaders Reborn",
      lookup,
    });
    expect(validReport).toEqual({ isLegal: true, issues: [] });

    const invalidReport = evaluateDeckLegality({
      entries: [
        line("c1", geist.name, "1", "commander"),
        line("m1", island.name, "47", "main"),
        line("m2", wrath.name, "1", "main"),
        line("s1", island.name, "11", "sideboard"),
      ],
      formatName: "Tiny Leaders Reborn",
      lookup,
    });
    expect(invalidReport.isLegal).toBe(false);
    expect(invalidReport.issues).toContain(
      "Tiny Leaders Reborn decks need exactly 50 cards (49/50).",
    );
    expect(invalidReport.issues).toContain(
      "Sideboard can have at most 10 cards (11/10).",
    );
    expect(invalidReport.issues).toContain(
      "Day of Judgment exceeds Tiny Leaders Reborn’s mana value 3 limit.",
    );
  });
});
