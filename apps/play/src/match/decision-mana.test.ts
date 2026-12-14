import { expect, test } from "bun:test";
import { attackCostLabel, decisionMana, manaOrder, splitManaRows } from "./decision-mana";

test("attack payments use printed symbols and keep life explicit", () => {
  expect(attackCostLabel(2, 2, 0)).toBe("Pay {2}{W}{W}");
  expect(attackCostLabel(2, 1, 2)).toBe("Pay {2}{W} and 2 life");
  expect(attackCostLabel(2, 0, 4)).toBe("Pay {2} and 4 life");
  expect(attackCostLabel(0, 0, 2)).toBe("Pay 2 life");
  expect(attackCostLabel(0, 1, 0)).toBe("Pay {W}");
  expect(attackCostLabel(0, 0, 0)).toBe("Pay {0}");
  expect(attackCostLabel(37, 400, 2)).toBe("Pay 37 generic mana and 400 × {W} and 2 life");
});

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
