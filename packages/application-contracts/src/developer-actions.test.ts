import { expect, test } from "bun:test";
import { developerChangeSchema, playerActionSchema } from "./player-actions.ts";

test("developer changes carry a concrete card and cannot choose another seat", () => {
  const action = {
    kind: "developer",
    change: {
      kind: "give-card",
      name: "Forest",
      definitionId: crypto.randomUUID(),
      printingId: crypto.randomUUID(),
    },
  };
  expect(playerActionSchema.parse(action)).toEqual(action);
  expect(
    playerActionSchema.safeParse({ ...action, seatId: crypto.randomUUID() })
      .success,
  ).toBe(false);
  expect(
    developerChangeSchema.safeParse({ ...action.change, printingId: undefined })
      .success,
  ).toBe(false);
  expect(developerChangeSchema.safeParse({ kind: "random" }).success).toBe(
    false,
  );
});

test("mana requires six bounded quantities with a positive total", () => {
  const valid = (amounts: number[]) =>
    developerChangeSchema.safeParse({
      kind: "add-mana",
      amounts: amounts.map(String),
    }).success;
  expect(valid([0, 0, 0, 0, 0, 1])).toBe(true);
  expect(
    developerChangeSchema.safeParse({
      kind: "add-mana",
      amounts: [0, 0, 0, 0, 0, 1],
    }).success,
  ).toBe(false);
  expect(valid([1, 1, 1, 1, 1])).toBe(false);
  for (const value of [0, -1, 1000, 0.5])
    expect(valid([0, 0, value, 0, 0, 0])).toBe(false);
});

test("life can be lethal and player counters must have positive, whole amounts", () => {
  expect(
    developerChangeSchema.safeParse({ kind: "set-life", total: "0" }).success,
  ).toBe(true);
  for (const counter of ["experience", "poison", "energy"]) {
    const change = { kind: "add-counters", counter };
    expect(
      developerChangeSchema.safeParse({ ...change, amount: "1" }).success,
    ).toBe(true);
    expect(
      developerChangeSchema.safeParse({ ...change, amount: "0" }).success,
    ).toBe(false);
  }
});
