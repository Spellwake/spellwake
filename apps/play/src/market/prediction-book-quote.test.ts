import { describe, expect, test } from "bun:test";
import {
  formatMultiplier,
  quotePredictionBetFromBook,
  summarizePredictionBook,
} from "./prediction-book-quote";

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

  test("supports customLimitCostCoins for Limit orders", () => {
    const book = [
      { side: "no" as const, limitCost: "36", quantity: "10" }, // taker YES at 64
    ];
    const resting = quotePredictionBetFromBook(book, "yes", 200, 50);
    expect(resting.limitCostCoins).toBe(50);
    expect(resting.contracts).toBe(4);
    expect(resting.win).toBe(400);
    expect(resting.matchedContracts).toBe(0);

    const crossing = quotePredictionBetFromBook(book, "yes", 200, 65);
    expect(crossing.limitCostCoins).toBe(65);
    expect(crossing.contracts).toBe(3);
    expect(crossing.win).toBe(300);
    expect(crossing.matchedContracts).toBe(3);
  });
});

describe("summarizePredictionBook", () => {
  test("computes best taker prices, implied multipliers, and summed depths", () => {
    const book = [
      { side: "yes" as const, limitCost: "64", quantity: "900" },
      { side: "yes" as const, limitCost: "60", quantity: "500" },
      { side: "no" as const, limitCost: "36", quantity: "520" },
      { side: "no" as const, limitCost: "32", quantity: "300" },
    ];
    const summary = summarizePredictionBook(book);
    expect(summary.yesPriceCents).toBe(64);
    expect(summary.noPriceCents).toBe(36);
    expect(summary.yesMultiplier).toBe("1.56");
    expect(summary.noMultiplier).toBe("2.78");
    expect(summary.yesDepth).toBe(1400);
    expect(summary.noDepth).toBe(820);
    expect(summary.hasYesLiquidity).toBe(true);
    expect(summary.hasNoLiquidity).toBe(true);
  });

  test("defaults empty book to 50c/50c and 2.00x", () => {
    const summary = summarizePredictionBook([]);
    expect(summary.yesPriceCents).toBe(50);
    expect(summary.noPriceCents).toBe(50);
    expect(summary.yesMultiplier).toBe(formatMultiplier(50));
    expect(summary.yesDepth).toBe(0);
    expect(summary.noDepth).toBe(0);
    expect(summary.hasYesLiquidity).toBe(false);
    expect(summary.hasNoLiquidity).toBe(false);
  });
});
