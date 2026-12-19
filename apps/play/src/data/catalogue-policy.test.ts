import { describe, expect, test } from "bun:test";
import { isExcludedCatalogueCard } from "./catalogue-policy";

describe("isExcludedCatalogueCard", () => {
  test("excludes Planechase planes, phenomena, schemes, tokens, emblems, vanguards, art series, and front cards", () => {
    expect(
      isExcludedCatalogueCard({ layout: "planar", typeLine: "Plane — Lorwyn" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: null, typeLine: "Plane — Lorwyn" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "planar", typeLine: "Phenomenon" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: null, typeLine: "Phenomenon" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "scheme", typeLine: "Scheme" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "token", typeLine: "Token Creature — Elf" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({
        layout: "flip",
        typeLine: "Token Enchantment — Aura Role // Token Enchantment — Aura Role",
      }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "emblem", typeLine: "Emblem" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "vanguard", typeLine: "Vanguard" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "art_series", typeLine: "Card // Card" }),
    ).toBe(true);
    expect(
      isExcludedCatalogueCard({ layout: "front_card", typeLine: "Card" }),
    ).toBe(true);
  });

  test("keeps normal playable cards including Planeswalkers, Battles, Split cards, and Lands", () => {
    expect(
      isExcludedCatalogueCard({ layout: "normal", typeLine: "Land" }),
    ).toBe(false);
    expect(
      isExcludedCatalogueCard({
        layout: "normal",
        typeLine: "Legendary Planeswalker — Jace",
      }),
    ).toBe(false);
    expect(
      isExcludedCatalogueCard({
        layout: "transform",
        typeLine: "Battle — Siege // Legendary Creature — Dinosaur",
      }),
    ).toBe(false);
    expect(
      isExcludedCatalogueCard({
        layout: "split",
        typeLine: "Instant // Instant",
      }),
    ).toBe(false);
  });
});
