import { describe, expect, test } from "bun:test";
import {
  CANADIAN_HIGHLANDER_MAX_POINTS,
  cardPointsInCanlander,
  evaluateCanlanderDeck,
  isCanadianHighlanderFormat,
} from "./canlander-points";

describe("canlander-points", () => {
  test("identifies Canadian Highlander by key or display name", () => {
    expect(
      isCanadianHighlanderFormat({
        key: "canadian-highlander",
        name: "Canadian Highlander",
      }),
    ).toBe(true);
    expect(isCanadianHighlanderFormat({ name: "Canlander" })).toBe(true);
    expect(isCanadianHighlanderFormat({ key: "vintage", name: "Vintage" })).toBe(
      false,
    );
  });

  test("scores pointed cards and warns on budget, disallowed sections, and deck size", () => {
    expect(cardPointsInCanlander("Black Lotus")).toBe(7);
    expect(cardPointsInCanlander("Thassa’s Oracle")).toBe(7);
    expect(cardPointsInCanlander("Lightning Bolt")).toBe(0);

    const legal = evaluateCanlanderDeck([
      { id: "1", name: "Black Lotus", quantity: "1", section: "main" },
      { id: "2", name: "Mox Sapphire", quantity: "1", section: "main" },
      { id: "3", name: "Island", quantity: "98", section: "main" },
    ]);
    expect(legal.totalPoints).toBe(10);
    expect(legal.maxPoints).toBe(CANADIAN_HIGHLANDER_MAX_POINTS);
    expect(legal.warnings).toEqual([]);

    const overBudget = evaluateCanlanderDeck([
      { id: "1", name: "Black Lotus", quantity: "1", section: "main" },
      { id: "2", name: "Sol Ring", quantity: "1", section: "main" },
      { id: "3", name: "Pyroblast", quantity: "1", section: "sideboard" },
      { id: "4", name: "Island", quantity: "90", section: "main" },
    ]);
    expect(overBudget.totalPoints).toBe(11);
    expect(overBudget.hasDisallowedSections).toBe(true);
    expect(overBudget.warnings.length).toBe(3);
  });
});
