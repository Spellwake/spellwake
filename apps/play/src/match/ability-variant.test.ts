import { expect, test } from "bun:test";
import { playerAbilityViewSchema } from "@spellwake/application-contracts";
import { abilityVariant } from "./ability-variant";

const base = { kind: "activated", handle: "ability", label: "Variable cost" };
const first = { kind: "object", handle: "first" } as const;
const second = { kind: "stack", handle: "second" } as const;

test("X steps follow offered values and use only that value's targets and costs", () => {
  const ability = playerAbilityViewSchema.parse({
    ...base,
    activation: {
      source: "card",
      targets: [first],
      paySources: ["island"],
      xChoices: [
        { x: 1, cost: "{1}", targets: [first], paySources: ["forest"] },
        { x: 4, cost: "{4}", targets: [second], paySources: ["mountain"] },
        { x: 8, cost: "" },
      ],
    },
  });
  expect(abilityVariant(ability, -1)).toBeNull();
  expect(abilityVariant(ability, 3)).toBeNull();
  expect(abilityVariant(ability, 0)).toEqual({
    value: 1, cost: "{1}", less: false, more: true,
    targets: [first], paySources: ["forest"],
  });
  expect(abilityVariant(ability, 1)).toEqual({
    value: 4, cost: "{4}", less: true, more: true,
    targets: [second], paySources: ["mountain"],
  });
  expect(abilityVariant(ability, 2)).toEqual({
    value: 8, cost: "", less: true, more: false,
    targets: undefined, paySources: [],
  });
});

test("an empty offer never turns into an unrestricted X control", () => {
  const ability = playerAbilityViewSchema.parse({
    ...base, activation: { source: "card", xChoices: [] },
  });
  expect(abilityVariant(ability, 0)).toBeNull();
});

test("ordinary targets and payment previews remain attached to their ability", () => {
  const ability = playerAbilityViewSchema.parse({
    ...base, activation: { source: "card", targets: [first], paySources: ["land"] },
  });
  expect(abilityVariant(ability, 0)).toMatchObject({
    value: 0, targets: [first], paySources: ["land"],
  });
});
