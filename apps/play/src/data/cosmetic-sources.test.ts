import { expect, test } from "bun:test";
import { appearanceSchema } from "@spellwake/application-contracts";
import {
  appearanceOf,
  resolveDefaultSelection,
  sameAppearance,
  selectionOf,
  withWickListing,
} from "../cosmetics/connected-cosmetics";
import {
  firstChoice,
  matching,
  sameSelection,
  type CosmeticItem,
  type DefaultSelection,
} from "../cosmetics/cosmetic-sources";

const items: CosmeticItem[] = [
  { id: "s1", name: "Classic", kind: "sleeve", look: null },
  { id: "s2", name: "Midnight", kind: "sleeve", look: null },
  { id: "d1", name: "Midnight", kind: "dice", look: null },
];
const selection: DefaultSelection = {
  sleeve: "s1",
  back: "b1",
  dice: "d1",
  playmat: null,
  card_effect: "ce1",
  sleeve_effect: "se1",
  playmat_effect: "pe1",
  pet: null,
};

test("search matches names within one category, in the source's order", () => {
  expect(matching(items, "sleeve", "").map((item) => item.id)).toEqual([
    "s1",
    "s2",
  ]);
  expect(matching(items, "sleeve", "  MID ").map((item) => item.id)).toEqual([
    "s2",
  ]);
  expect(matching(items, "dice", "classic")).toEqual([]);
  expect(matching(items, "playmat", "")).toEqual([]);
});

test("the first choice of an empty category is None", () => {
  expect(firstChoice(items, "sleeve")).toBe("s1");
  expect(firstChoice(items, "pet")).toBeNull();
});

test("selections are compared only in the categories a source has", () => {
  const other = { ...selection, pet: "p1" };
  expect(sameSelection(selection, other, ["sleeve", "back", "dice"])).toBe(
    true,
  );
  expect(sameSelection(selection, other, ["sleeve", "pet"])).toBe(false);
  expect(
    sameSelection(selection, { ...selection, playmat: "m1" }, ["playmat"]),
  ).toBe(false);
});

const wick: CosmeticItem = {
  id: "e0000007-0001-4000-8000-000000000001",
  name: "Wick",
  kind: "pet",
  look: null,
};
const legacy = {
  sleeveId: null,
  backId: "e0000001-0001-4000-8000-000000000001",
  diceId: "e0000002-0001-4000-8000-000000000001",
  playmatId: null,
};

test("Wick round-trips through the appearance contract and can be removed", () => {
  const equipped = appearanceSchema.parse({ ...legacy, petId: wick.id });
  expect(appearanceOf(selectionOf(equipped))).toEqual(equipped);
  const cleared = appearanceOf({ ...selectionOf(equipped), pet: null })!;
  expect(appearanceSchema.parse(cleared).petId).toBeNull();
  expect(sameAppearance(appearanceSchema.parse(legacy), cleared)).toBe(true);
  expect(sameAppearance(cleared, equipped)).toBe(false);
  expect(appearanceSchema.safeParse({ ...legacy, petId: "Wick" }).success).toBe(
    false,
  );
});

test("only owned pets resolve and ownership alone never auto-equips Wick", () => {
  const equipped = { ...legacy, petId: wick.id };
  const owned = [...items, wick];
  expect(matching(owned, "pet", " wi ")).toEqual([wick]);
  expect(resolveDefaultSelection(equipped, owned).pet).toBe(wick.id);
  expect(resolveDefaultSelection(legacy, owned).pet).toBeNull();
  expect(resolveDefaultSelection(equipped, items).pet).toBeNull();
  expect(
    resolveDefaultSelection({ ...legacy, petId: "d1" }, owned).pet,
  ).toBeNull();
});

test("Wick uses paid checkout while the catalogue is loading", () => {
  const catalogue = withWickListing([]);
  expect(matching(catalogue, "pet", "")).toEqual([
    { ...wick, price: "$4.99", isSold: true, isOwned: false },
  ]);
});

test("server ownership and price replace the bundled listing without duplicating Wick", () => {
  const listing = { ...wick, isSold: true, price: "$3.99" };
  for (const isOwned of [false, true]) {
    const item = { ...listing, isOwned };
    expect(withWickListing([item])).toEqual([item]);
  }
});
