import { expect, test } from "bun:test";
import { petForId } from "@spellwake/game-scene";
import { appearanceSchema } from "@spellwake/application-contracts";
import {
  appearanceOf,
  resolveDefaultSelection,
  sameAppearance,
  selectionOf,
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

test("saved backs cannot change silently when ownership changes", () => {
  const selected = { ...legacy, backId: "selected" };
  const other: CosmeticItem = { id: "other", name: "Other", kind: "back", look: null };
  expect(resolveDefaultSelection(selected, [other]).back).toBeNull();
  const owned = [...items, other, { ...other, id: selected.backId }];
  const defaults = resolveDefaultSelection(selected, owned);
  expect(defaults.back).toBe(selected.backId);
  expect(defaults.sleeve).toBeNull();
  expect(appearanceOf(defaults)?.sleeveId).toBeNull();
});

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
  const withEffects = appearanceSchema.parse({
    ...legacy,
    cardEffectId: "e0000001-0001-4000-8000-000000000003",
    sleeveEffectId: "e0000002-0001-4000-8000-000000000004",
    playmatEffectId: "e0000004-0001-4000-8000-000000000006",
  });
  expect(withEffects.cardEffectId).toBe("e0000001-0001-4000-8000-000000000003");
  expect(withEffects.sleeveEffectId).toBe("e0000002-0001-4000-8000-000000000004");
  expect(withEffects.playmatEffectId).toBe("e0000004-0001-4000-8000-000000000006");
  expect(
    appearanceSchema.safeParse({ ...legacy, cardEffectId: "not-a-uuid" }).success,
  ).toBe(false);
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

test("Pets equip independently and never substitute for a revoked pet", () => {
  const cinder: CosmeticItem = {
    ...wick,
    id: "e0000007-0002-4000-8000-000000000001",
    name: "Cinder",
  };
  const rattle: CosmeticItem = {
    ...wick,
    id: "e0000007-0003-4000-8000-000000000001",
    name: "Rattle",
  };
  const gilt: CosmeticItem = {
    ...wick,
    id: "e0000007-0004-4000-8000-000000000001",
    name: "Gilt",
  };
  const thistle: CosmeticItem = {
    ...wick,
    id: "e0000007-0005-4000-8000-000000000001",
    name: "Thistle",
  };
  expect(petForId(gilt.id)?.action).toBe("Make Gilt flip a coin");
  expect(petForId(thistle.id)?.action).toBe("Make Thistle grow wildflowers");
  expect(petForId(rattle.id)?.action).toBe("Make Rattle fall apart");
  expect(petForId(wick.id)?.action).toBe("Stoke Wick");
  expect(petForId(cinder.id)?.action).toBe("Make Cinder breathe fire");
  expect(petForId("unrecognized")).toBeUndefined();
  const batch: CosmeticItem[] = [
    { ...wick, id: "e0000007-0006-4000-8000-000000000001", name: "Hollow" },
    { ...wick, id: "e0000007-0007-4000-8000-000000000001", name: "Bracken" },
    { ...wick, id: "e0000007-0008-4000-8000-000000000001", name: "Opal" },
    { ...wick, id: "e0000007-0009-4000-8000-000000000001", name: "Vesper" },
    { ...wick, id: "e0000007-000a-4000-8000-000000000001", name: "Tock" },
    { ...wick, id: "e0000007-000b-4000-8000-000000000001", name: "Ouro" },
    { ...wick, id: "e0000007-000c-4000-8000-000000000001", name: "Blot" },
  ];
  expect(batch.map((pet) => petForId(pet.id)?.action)).toEqual([
    "Draw in Hollow’s disk",
    "Have Bracken cast a spell",
    "Make Opal wobble",
    "Turn Vesper into stardust",
    "Wind Tock until he rings",
    "Make Ouro spin on his edge",
    "Have Blot write a rune",
  ]);
  const pets = [wick, cinder, rattle, gilt, thistle, ...batch];
  const owned = [...items, ...pets];
  expect(matching(owned, "pet", " cIN ")).toEqual([cinder]);
  for (const pet of pets) {
    const appearance = appearanceSchema.parse({ ...legacy, petId: pet.id });
    expect(resolveDefaultSelection(appearance, owned).pet).toBe(pet.id);
    const revoked = owned.filter((item) => item !== pet);
    expect(resolveDefaultSelection(appearance, revoked).pet).toBeNull();
  }
});
