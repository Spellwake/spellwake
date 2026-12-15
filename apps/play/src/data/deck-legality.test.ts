import { describe, expect, test } from "bun:test";
import type { BuilderCard } from "./builder-catalogue";
import type { DeckLine } from "./deck-draft";
import {
  canBeCommander,
  evaluateDeckLegality,
  inferDeckFormat,
} from "./deck-rules";

const makeCard = (
  name: string,
  overrides: Partial<BuilderCard> = {},
): BuilderCard => ({
  name,
  faceUrl: "",
  artUrl: "",
  cost: [],
  manaValue: 1,
  type: "Creature — Human",
  rules: "",
  artist: null,
  colors: ["U"],
  legality: {
    standard: "legal",
    pioneer: "legal",
    modern: "legal",
    legacy: "legal",
    vintage: "legal",
    commander: "legal",
  },
  printing: null,
  rarity: "common",
  ...overrides,
});

const line = (
  name: string,
  quantity: string,
  section: DeckLine["section"] = "main",
): DeckLine => ({
  id: `${section}:${name}`,
  name,
  quantity,
  section,
});

describe("deck legality & format inference", () => {
  test("Pauper Commander allows uncommon creatures as commander but rejects common/rare creatures", () => {
    expect(
      canBeCommander(
        makeCard("Tatyova, Benthic Druid", {
          type: "Legendary Creature — Merfolk Druid",
          rarity: "uncommon",
        }),
        "Pauper Commander",
      ),
    ).toBe(true);
    expect(
      canBeCommander(
        makeCard("Sprite Dragon", {
          type: "Creature — Faerie Dragon",
          rarity: "uncommon",
        }),
        "Pauper Commander",
      ),
    ).toBe(true);
    expect(
      canBeCommander(
        makeCard("Llanowar Elves", {
          type: "Creature — Elf Druid",
          rarity: "common",
        }),
        "Pauper Commander",
      ),
    ).toBe(false);
    expect(
      canBeCommander(
        makeCard("Ragavan, Nimble Pilferer", {
          type: "Legendary Creature — Monkey Pirate",
          rarity: "mythic",
        }),
        "Pauper Commander",
      ),
    ).toBe(false);
  });

  test("Commander legality catches missing commander, wrong size, off-color identity, and duplicate copies", () => {
    const cards = new Map<string, BuilderCard>([
      [
        "Talrand, Sky Summoner",
        makeCard("Talrand, Sky Summoner", {
          type: "Legendary Creature — Merfolk Wizard",
          colors: ["U"],
          rarity: "rare",
        }),
      ],
      [
        "Lightning Bolt",
        makeCard("Lightning Bolt", {
          type: "Instant",
          colors: ["R"],
        }),
      ],
      [
        "Island",
        makeCard("Island", {
          type: "Basic Land — Island",
          colors: [],
        }),
      ],
    ]);

    const missingCmd = evaluateDeckLegality({
      entries: [line("Island", "99"), line("Lightning Bolt", "2")],
      formatName: "Commander",
      lookup: (n) => cards.get(n),
    });
    expect(missingCmd.isLegal).toBe(false);
    expect(missingCmd.issues.some((i) => i.includes("Add a commander"))).toBe(
      true,
    );
    expect(missingCmd.issues.some((i) => i.includes("100 cards"))).toBe(true);
    expect(
      missingCmd.issues.some((i) => i.includes("Too many copies of Lightning Bolt")),
    ).toBe(true);

    const offColor = evaluateDeckLegality({
      entries: [
        line("Talrand, Sky Summoner", "1", "commander"),
        line("Island", "98"),
        line("Lightning Bolt", "1"),
      ],
      formatName: "Commander",
      lookup: (n) => cards.get(n),
    });
    expect(offColor.isLegal).toBe(false);
    expect(
      offColor.issues.some((i) => i.includes("color identity")),
    ).toBe(true);
  });

  test("Canadian Highlander catches points over 10 and banned cards", () => {
    const cards = new Map<string, BuilderCard>([
      [
        "Island",
        makeCard("Island", {
          type: "Basic Land — Island",
          colors: [],
        }),
      ],
      [
        "Banned Card",
        makeCard("Banned Card", {
          legality: { vintage: "banned" },
        }),
      ],
    ]);

    const report = evaluateDeckLegality({
      entries: [line("Island", "99"), line("Banned Card", "1")],
      formatName: "Canadian Highlander",
      lookup: (n) => cards.get(n),
      canlanderPoints: { total: 12, budget: 10 },
    });
    expect(report.isLegal).toBe(false);
    expect(report.issues.some((i) => i.includes("points exceed 10"))).toBe(true);
    expect(report.issues.some((i) => i.includes("Banned Card"))).toBe(true);
  });

  test("inferDeckFormat picks Vintage for Power 9 lists and Commander when a commander is present", () => {
    const formats = [
      { id: "std", name: "Standard" },
      { id: "mod", name: "Modern" },
      { id: "leg", name: "Legacy" },
      { id: "vin", name: "Vintage" },
      { id: "cmd", name: "Commander" },
    ];
    const lotus = makeCard("Black Lotus", {
      legality: {
        standard: "not_legal",
        modern: "not_legal",
        legacy: "banned",
        vintage: "restricted",
      },
    });

    expect(
      inferDeckFormat({
        entries: [{ name: "Black Lotus", section: "main", quantity: "1" }],
        formats,
        lookup: () => lotus,
      })?.id,
    ).toBe("vin");

    expect(
      inferDeckFormat({
        entries: [{ name: "Atraxa", section: "commander", quantity: "1" }],
        formats,
        lookup: () => undefined,
      })?.id,
    ).toBe("cmd");
  });
});
