import { describe, expect, test } from "bun:test";
import {
  autoCompleteLimitedDeck,
  suggestBasicsForPool,
} from "./limited-mana-suggester";
import type { EventCard } from "./event-types";

function card(partial: Partial<EventCard> & { name: string }): EventCard {
  return {
    id: partial.id ?? partial.name,
    name: partial.name,
    cost: partial.cost ?? [],
    manaValue: partial.manaValue ?? 2,
    color: partial.color ?? "B",
    typeLine: partial.typeLine ?? "Creature",
    oracleText: partial.oracleText ?? "",
    rarity: partial.rarity ?? "common",
  };
}

describe("suggestBasicsForPool", () => {
  test("returns all zeros for an empty mainboard", () => {
    const res = suggestBasicsForPool([], 40);
    expect(res.totalBasics).toBe(0);
    expect(res.basics).toEqual({ W: 0, U: 0, B: 0, R: 0, G: 0 });
  });

  test("does not add off-color basics for hybrid mana in a mono-color deck", () => {
    const monoBlackWithHybrid: EventCard[] = [
      ...Array.from({ length: 20 }, (_, i) =>
        card({ name: `Black Spell ${i}`, cost: ["1", "B"], color: "B" }),
      ),
      card({
        name: "Corpseberry Cultivator",
        cost: ["1", "B/G", "B/G"],
        manaValue: 3,
        color: "M",
      }),
    ];
    const res = suggestBasicsForPool(monoBlackWithHybrid, 40);
    expect(res.basics.G).toBe(0);
    expect(res.basics.B).toBe(res.totalBasics);
    // Low-curve (avg MV ~2.05) WIP deck clamps to 16 lands (aggro ideal) rather than 19.
    expect(res.totalBasics).toBe(16);
  });

  test("guarantees splash minimum basics for a 1-card splash in 40-card Limited", () => {
    const pool: EventCard[] = [
      ...Array.from({ length: 11 }, (_, i) =>
        card({ name: `Black Spell ${i}`, cost: ["1", "B"], manaValue: 2, color: "B" }),
      ),
      ...Array.from({ length: 11 }, (_, i) =>
        card({ name: `Green Spell ${i}`, cost: ["1", "G"], manaValue: 2, color: "G" }),
      ),
      card({
        name: "Fabled Passage",
        cost: [],
        manaValue: 0,
        color: "L",
        typeLine: "Land",
        oracleText: "{T}, Sacrifice Fabled Passage: Search your library for a basic land card, put it onto the battlefield tapped, then shuffle.",
        rarity: "rare",
      }),
      card({
        name: "Banishing Light",
        cost: ["2", "W"],
        manaValue: 3,
        color: "W",
        typeLine: "Enchantment",
        rarity: "uncommon",
      }),
    ];
    const res = suggestBasicsForPool(pool, 40);
    // With Fabled Passage (0.75) + 3-source splash floor, White must get >= 2-3 Plains, never 0.
    expect(res.basics.W).toBeGreaterThanOrEqual(2);
    expect(res.basics.B).toBeGreaterThan(res.basics.W);
    expect(res.basics.G).toBeGreaterThan(res.basics.W);
  });

  test("clamps land count to playable band for WIP 26-spell decks instead of suggesting 14 lands", () => {
    const wipSpells = Array.from({ length: 26 }, (_, i) =>
      card({
        name: `Spell ${i}`,
        cost: i % 2 === 0 ? ["1", "B"] : ["1", "G"],
        manaValue: 3,
        color: i % 2 === 0 ? "B" : "G",
      }),
    );
    const res = suggestBasicsForPool(wipSpells, 40);
    expect(res.totalBasics).toBe(17);
    expect(res.spellDelta).toBe(3); // 26 + 17 - 40 = 3 cards over 40
  });

  test("weights early 1–2 drops higher than 5-drops", () => {
    const pool: EventCard[] = [
      ...Array.from({ length: 11 }, (_, i) =>
        card({ name: `G1-${i}`, cost: ["G"], manaValue: 1, color: "G" }),
      ),
      ...Array.from({ length: 11 }, (_, i) =>
        card({ name: `B5-${i}`, cost: ["4", "B"], manaValue: 5, color: "B" }),
      ),
    ];
    const res = suggestBasicsForPool(pool, 40);
    expect(res.basics.G).toBeGreaterThan(res.basics.B);
  });

  test("accounts for nonbasic dual lands when balancing remaining basics", () => {
    const pool: EventCard[] = [
      ...Array.from({ length: 10 }, (_, i) =>
        card({ name: `B-${i}`, cost: ["1", "B"], manaValue: 2, color: "B" }),
      ),
      ...Array.from({ length: 10 }, (_, i) =>
        card({ name: `G-${i}`, cost: ["1", "G"], manaValue: 2, color: "G" }),
      ),
      ...Array.from({ length: 3 }, (_, i) =>
        card({
          name: `BR Dual ${i}`,
          typeLine: "Land",
          manaValue: 0,
          color: "L",
          oracleText: "{T}: Add {B} or {R}.",
        }),
      ),
    ];
    const res = suggestBasicsForPool(pool, 40);
    // 3 existing Black sources from BR duals -> needs more Forests than Swamps to equalize total sources.
    expect(res.basics.G).toBeGreaterThan(res.basics.B);
  });

  test("autoCompleteLimitedDeck fills short decks from sideboard + suggested basics up to 40", () => {
    const shortMain: EventCard[] = Array.from({ length: 15 }, (_, i) =>
      card({
        id: `main-${i}`,
        name: `Main Spell ${i}`,
        cost: i % 2 === 0 ? ["1", "B"] : ["1", "G"],
        manaValue: 2,
        color: i % 2 === 0 ? "B" : "G",
      }),
    );
    const sideboard: EventCard[] = Array.from({ length: 8 }, (_, i) =>
      card({
        id: `side-${i}`,
        name: `Side Spell ${i}`,
        cost: i % 2 === 0 ? ["2", "B"] : ["2", "G"],
        manaValue: 3,
        color: i % 2 === 0 ? "B" : "G",
        rarity: i === 0 ? "rare" : "common",
      }),
    );
    const res = autoCompleteLimitedDeck(
      shortMain,
      sideboard,
      { W: 0, U: 0, B: 0, R: 0, G: 0 },
      40,
    );
    const total =
      res.mainboard.length +
      res.basics.W +
      res.basics.U +
      res.basics.B +
      res.basics.R +
      res.basics.G;
    expect(total).toBe(40);
    expect(res.mainboard.length).toBeGreaterThan(15);
    expect(res.addedCount).toBe(25);
  });
});
