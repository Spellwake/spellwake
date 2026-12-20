import { expect, test } from "bun:test";
import { attackCostLabel, combatPaymentLabel, decisionMana, manaOrder, splitManaRows, toggleReversal } from "./decision-mana";
import { attackCostPayment } from "./decision-drafts";

test("fixed life and automatic costs are shown independently of Phyrexian symbols", () => {
  const domain = { kind: "attack-cost" as const, generic: "0", whitePhyrexian: "0", life: "3" };
  expect(combatPaymentLabel(domain, 0)).toBe("Pay 3 life");
  expect(attackCostPayment(domain, [], 0)).toEqual({
    kind: "pay-attack-cost", lifeSymbols: "0", payment: { spend: [] },
  });
  expect(combatPaymentLabel({ ...domain, whitePhyrexian: "2", extraCosts: [
    { kind: "tap", count: 1 }, { kind: "sacrifice", count: 2 },
  ] }, 1)).toBe("Pay {W} and 5 life · Tap a permanent · Sacrifice 2 permanents");
  expect(combatPaymentLabel({ ...domain, life: "0", extraCosts: [
    { kind: "return-to-hand", count: 1 },
  ] }, 0)).toBe("Return a permanent to hand");
});

test("selective mana reversal closes dependencies in both directions", () => {
  const domain = {
    kind: "attack-cost" as const, generic: "1", whitePhyrexian: "0",
    activations: [[], [0], [1], [], [3]].map((dependsOn, id) => ({
      dependsOn, id, source: null, reversible: id !== 4,
    })),
  };
  expect(toggleReversal(domain, [], 0)).toEqual([0, 1, 2]);
  expect(toggleReversal(domain, [0, 1, 2], 1)).toEqual([2]);
  expect(toggleReversal(domain, [], 3)).toBeNull();
  expect(toggleReversal(domain, [], 4)).toBeNull();
});

test("attack payments use printed symbols and keep life explicit", () => {
  expect(attackCostLabel(2, 2, 0)).toBe("Pay {2}{W}{W}");
  expect(attackCostLabel(2, 1, 2)).toBe("Pay {2}{W} and 2 life");
  expect(attackCostLabel(2, 0, 4)).toBe("Pay {2} and 4 life");
  expect(attackCostLabel(0, 0, 2)).toBe("Pay 2 life");
  expect(attackCostLabel(0, 1, 0)).toBe("Pay {W}");
  expect(attackCostLabel(0, 0, 0)).toBe("Pay {0}");
  expect(attackCostLabel(37, 400, 2)).toBe("Pay 37 generic mana, 400 × {W}, and 2 life");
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
