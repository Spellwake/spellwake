import { expect, test } from "bun:test";
import { groupSection, sectionCount, type DeckLine } from "./deck-draft";
import { tagKey, updateTags } from "./deck-tags";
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
test("tags follow printings and moves, preserve partial selections and never inflate deck totals", () => {
  const tags = updateTags({}, [card], [], ["Damage", "Removal", "Removal"]);
  const reprint: DeckLine = {
    ...card,
    section: "sideboard",
    card: { definitionId: "shock", printingId: "two" },
  };
  expect(tags[tagKey(reprint)]).toEqual(["Damage", "Removal"]);
  const tagsOf = (line: DeckLine) => tags[tagKey(line)] ?? [];
  const rows = [card, land, reprint];
  const groups = groupSection(
    rows,
    "main",
    { groupBy: "tags", sortBy: "type", tagsOf },
    lookup,
  );
  expect(groups.map((g) => [g.label, g.count])).toEqual([
    ["#Damage", 2n],
    ["#Removal", 2n],
    ["Untagged", 1n],
  ]);
  expect(sectionCount(rows, "main")).toBe(3n);
  expect(
    groupSection(
      rows,
      "main",
      { groupBy: "typeTags", sortBy: "color", tagsOf },
      lookup,
    ).map((g) => g.label),
  ).toEqual(["Instants · #Damage", "Instants · #Removal", "Lands · Untagged"]);
  expect(updateTags(tags, [land, card], ["Damage"], ["Keep"])).toEqual({
    "official:shock": ["Removal", "Keep"],
    "name:ancient den": ["Keep"],
  });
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
