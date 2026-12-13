import { expect, test } from "bun:test";
import { decisionMana, manaOrder, splitManaRows } from "./decision-mana";

test("color choices honor WUBRG even when server options are reordered", () => {
  expect(["black", "green", "white", "red", "blue"].sort(manaOrder)).toEqual([
    "white",
    "blue",
    "black",
    "red",
    "green",
  ]);
  expect(decisionMana("colourless")?.symbol).toBe("C");
  expect(decisionMana("Blue")?.symbol).toBe("U");
});

test("linked mana values preserve the first offered color and total", () => {
  const rows = splitManaRows(["red", "white"], "1", "0", "4");
  expect(rows).toEqual([
    { color: "white", index: 1, amount: 3n, more: "0", less: "2" },
    { color: "red", index: 0, amount: 1n, more: "2", less: "0" },
  ]);
});

test("mana steppers honor a positive minimum and never step beyond the available total", () => {
  const rows = splitManaRows(["blue", "green"], "2", "2", "5");
  expect(rows[0]?.less).toBeNull();
  expect(rows[1]?.more).toBeNull();
  const full = splitManaRows(["blue", "green"], "5", "2", "5");
  expect(full[0]?.more).toBeNull();
  expect(full[1]?.less).toBeNull();
});
