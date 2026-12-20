import { expect, test } from "bun:test";
import { primaryTypeOf, manaGroupOf } from "./card-groups";

test("mixed types keep the existing order across deck views", () => {
  expect(primaryTypeOf("Artifact Creature — Golem")).toBe("Creatures");
  expect(primaryTypeOf("Enchantment Artifact")).toBe("Artifacts");
  expect(primaryTypeOf("Battle")).toBe("Other");
  expect(manaGroupOf({ typeLine: "Land", manaValue: 0 })).toBe("Lands");
  expect(manaGroupOf({ typeLine: "Instant", manaValue: 1 })).toBe("1 or less");
  expect(manaGroupOf({ typeLine: "Creature", manaValue: 8 })).toBe("6+");
});
