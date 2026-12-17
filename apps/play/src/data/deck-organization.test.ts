import { expect, test } from "bun:test";
import { groupSection, sectionCount, type DeckLine } from "./deck-draft";
import { labelsFromMetadata } from "./deck-labels";
import type { CardMetadata } from "@spellwake/application-contracts";
const card: DeckLine = {
  id: "1",
  name: "Shock",
  quantity: "2",
  section: "main",
  card: { definitionId: "shock", printingId: "one" },
};
const land: DeckLine = {
  id: "2",
  name: "Ancient Den",
  quantity: "1",
  section: "main",
};
const lookup = (name: string) =>
  name === land.name
    ? { type: "Artifact Land", manaValue: 0, colors: [] }
    : { type: "Instant", manaValue: 1, colors: ["R"] };
test("each grouping includes every card in the section exactly once", () => {
  const rows: DeckLine[] = [
    card,
    land,
    { ...card, id: "3", section: "sideboard" },
  ];
  for (const groupBy of ["type", "mana", "color", "none"] as const) {
    const groups = groupSection(
      rows,
      "main",
      { groupBy, sortBy: "type" },
      lookup,
    );
    expect(groups.flatMap((g) => g.entries.map((e) => e.id)).sort()).toEqual([
      "1",
      "2",
    ]);
    expect(groups.reduce((sum, group) => sum + group.count, 0n)).toBe(
      sectionCount(rows, "main"),
    );
  }
});
test("mana grouping separates lands from free spells and color grouping uses actual colors", () => {
  const rows = [card, land, { ...card, id: "3", name: "Free" }];
  const facts = (name: string) =>
    name === "Free"
      ? { type: "Artifact", manaValue: 0, colors: [] }
      : lookup(name);
  expect(
    groupSection(rows, "main", { groupBy: "mana", sortBy: "name" }, facts).map(
      (g) => g.label,
    ),
  ).toEqual(["Mana value 0", "Mana value 1", "Lands"]);
  expect(
    groupSection(rows, "main", { groupBy: "color", sortBy: "type" }, facts).map(
      (g) => g.label,
    ),
  ).toEqual(["Colorless", "Red"]);
  expect(
    groupSection(rows, "main", { groupBy: "none", sortBy: "mana" }, facts)[0]
      ?.count,
  ).toBe(5n);
});
test("fallback metadata must match every saved printing and definition", () => {
  const meta: CardMetadata = {
    printingId: "one",
    definitionId: "shock",
    name: "Shock",
    oracleRef: "oracle",
    externalPrintingRef: "one",
    rarity: "common",
    finish: "nonfoil",
    setId: "set",
    setName: "Test",
    setCode: "TST",
    faces: [],
    rulesTextRef: null,
    imageUrl: null,
    legalities: {},
  };
  expect(labelsFromMetadata([card.card!], [meta])?.printings[0]?.id).toBe(
    "one",
  );
  expect(
    labelsFromMetadata([card.card!], [{ ...meta, definitionId: "other" }]),
  ).toBeNull();
  expect(
    labelsFromMetadata([card.card!], [{ ...meta, printingId: "two" }]),
  ).toBeNull();
});
