import { describe, expect, test } from "bun:test";
import { quotePredictionBetFromBook } from "./prediction-book-quote";

describe("quotePredictionBetFromBook", () => {
  test("respects upfront reservation limitCostCoins * contracts <= budget", () => {
    // Resting NO at 75 => taker YES costs 25 (qty 2); resting NO at 60 => taker YES costs 40 (qty 5)
    const book = [
      { side: "no" as const, limitCost: "75", quantity: "2" },
      { side: "no" as const, limitCost: "60", quantity: "5" },
    ];
    // At limit 25 -> 2 contracts (reserves 50 <= 130).
    // At limit 40 -> floor(130/40) = 3 contracts (reserves 120 <= 130, never exceeds 130!).
    const quote = quotePredictionBetFromBook(book, "yes", 130);
    expect(quote.matchedContracts).toBe(3);
    expect(quote.contracts).toBe(3);
    expect(quote.limitCostCoins).toBe(40);
    expect(quote.limitCostCoins * quote.contracts).toBeLessThanOrEqual(130);
    expect(quote.win).toBe(300);
  });

  test("falls back cleanly to 50/50 baseline when no opposing orders rest", () => {
    const quote = quotePredictionBetFromBook([], "no", 150);
    expect(quote.matchedContracts).toBe(0);
    expect(quote.contracts).toBe(3);
    expect(quote.win).toBe(300);
    expect(quote.limitCostCoins).toBe(50);
  });

  test("keeps small budgets below 50 coins valid within 1..=99", () => {
    const quote = quotePredictionBetFromBook([], "yes", 25);
    expect(quote.contracts).toBe(1);
    expect(quote.limitCostCoins).toBe(25);
    expect(quote.limitCostCoins * quote.contracts).toBeLessThanOrEqual(25);
  });

  test("ignores fractional or malformed opposing order levels", () => {
    const quote = quotePredictionBetFromBook(
      [{ side: "no", limitCost: "55.5", quantity: "10" }],
      "yes",
      100,
    );
    expect(quote.matchedContracts).toBe(0);
    expect(quote.limitCostCoins).toBe(50);
    expect(quote.contracts).toBe(2);
  });
});
