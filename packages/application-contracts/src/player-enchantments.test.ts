import { expect, test } from "bun:test";
import { playerPublicPropertiesSchema } from "./player-views.ts";

test("live enchantments can carry engine subtypes outside the editor palette", () => {
  const valid = (enchantmentTypes: string[]) =>
    playerPublicPropertiesSchema.safeParse({
      cardTypes: ["enchantment"], supertypes: [], landTypes: [], creatureTypes: [],
      colors: [], keywords: [], power: null, toughness: null, enchantmentTypes,
    }).success;
  expect(valid(["Aura", "Curse"])).toBe(true);
  expect(valid(["Plan"])).toBe(true);
  expect(valid(["Aura", "Aura"])).toBe(false);
  expect(valid(["unknown"])).toBe(false);
});
