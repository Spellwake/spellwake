import { describe, expect, test } from "bun:test";
import {
  computeManaCurve,
  deriveManaValueFromCost,
  entryCurveBucketIndex,
  formatPipCount,
  isCreatureEntry,
  isLandEntry,
  manaValueToBucketIndex,
  parseCurveQuantity,
} from "./mana-curve";

describe("mana-curve helpers", () => {
  test("parses valid quantities and ignores zero/invalid inputs", () => {
    expect(parseCurveQuantity("4")).toBe(4);
    expect(parseCurveQuantity(" 14 ")).toBe(14);
    expect(parseCurveQuantity(3)).toBe(3);
    expect(parseCurveQuantity("0")).toBe(0);
    expect(parseCurveQuantity("-2")).toBe(0);
    expect(parseCurveQuantity("abc")).toBe(0);
  });

  test("classifies lands, MDFC spell//lands, and creatures accurately", () => {
    expect(isLandEntry("Basic Land — Mountain")).toBe(true);
    expect(isLandEntry("Land Creature — Forest Dryad")).toBe(true);
    expect(isCreatureEntry("Land Creature — Forest Dryad")).toBe(false);
    // Front face is Instant on an MDFC spell//land -> counts as non-creature spell
    expect(isLandEntry("Instant // Land")).toBe(false);
    expect(isCreatureEntry("Artifact Creature — Construct")).toBe(true);
    // Substring "land" inside another word must not trigger land classification
    expect(isLandEntry("Creature — Highlander Warrior")).toBe(false);
    expect(isCreatureEntry("Creature — Highlander Warrior")).toBe(true);
  });

  test("derives mana value from standard, hybrid, twobrid, Phyrexian, and X costs", () => {
    expect(deriveManaValueFromCost(["R"])).toBe(1);
    expect(deriveManaValueFromCost(["1", "U", "U", "U"])).toBe(4);
    expect(deriveManaValueFromCost(["X", "R", "R"])).toBe(2);
    expect(deriveManaValueFromCost(["W/U", "W/U"])).toBe(2);
    expect(deriveManaValueFromCost(["2/B", "2/B"])).toBe(4);
    expect(deriveManaValueFromCost(["G/P"])).toBe(1);
    expect(deriveManaValueFromCost([])).toBeNull();
  });

  test("maps mana values into 1-, 2, 3, 4, 5, 6+ buckets", () => {
    expect(manaValueToBucketIndex(0)).toBe(0);
    expect(manaValueToBucketIndex(1)).toBe(0);
    expect(manaValueToBucketIndex(2)).toBe(1);
    expect(manaValueToBucketIndex(3)).toBe(2);
    expect(manaValueToBucketIndex(4)).toBe(3);
    expect(manaValueToBucketIndex(5)).toBe(4);
    expect(manaValueToBucketIndex(6)).toBe(5);
    expect(manaValueToBucketIndex(12)).toBe(5);
  });

  test("computes buckets, average MV, and WUBRG/C pip shares for a mixed deck", () => {
    const summary = computeManaCurve([
      { quantity: "4", subLabel: "Legendary Creature — Monkey Pirate", cost: ["R"], manaValue: 1 },
      { quantity: "4", subLabel: "Creature — Human Wizard", cost: ["1", "U"], manaValue: 2 },
      { quantity: "4", subLabel: "Instant", cost: ["U", "U"], manaValue: 2 },
      { quantity: "3", subLabel: "Instant", cost: ["1", "U", "U", "U"], manaValue: 4 },
      { quantity: "2", subLabel: "Creature — Dragon", cost: ["4", "R", "R"], manaValue: 6 },
      { quantity: "2", subLabel: "Artifact", cost: ["0"], manaValue: 0 },
      { quantity: "20", subLabel: "Basic Land — Mountain", cost: [], manaValue: 0 },
    ]);

    expect(summary.totalCards).toBe(39);
    expect(summary.creatureCount).toBe(10);
    expect(summary.nonCreatureCount).toBe(9);
    expect(summary.spellCount).toBe(19);
    expect(summary.landCount).toBe(20);
    expect(summary.buckets.map((b) => b.total)).toEqual([6, 8, 0, 3, 0, 2]);
    expect(summary.buckets[0]).toMatchObject({ creatures: 4, nonCreatures: 2, total: 6 });
    expect(summary.buckets[1]).toMatchObject({ creatures: 4, nonCreatures: 4, total: 8 });
    expect(summary.buckets[5]).toMatchObject({ creatures: 2, nonCreatures: 0, total: 2 });

    // Weighted MV: (4*1 + 4*2 + 4*2 + 3*4 + 2*6 + 2*0) / 19 = 44 / 19
    expect(summary.averageManaValue).toBeCloseTo(44 / 19, 5);

    // Pips: U = 4*1 + 4*2 + 3*3 = 21; R = 4*1 + 2*2 = 8; total = 29
    expect(summary.totalPips).toBe(29);
    expect(summary.pips).toEqual([
      { color: "U", count: 21, percent: 72 },
      { color: "R", count: 8, percent: 28 },
    ]);
  });

  test("handles hybrid, Phyrexian, twobrid, and explicit colorless pips", () => {
    const summary = computeManaCurve([
      { quantity: "4", subLabel: "Creature — Knight", cost: ["W/U", "W/U"], manaValue: 2 },
      { quantity: "2", subLabel: "Instant", cost: ["B/P"], manaValue: 1 },
      { quantity: "1", subLabel: "Creature — Eldrazi", cost: ["3", "C"], manaValue: 4 },
      { quantity: "2", subLabel: "Sorcery", cost: ["2/G"], manaValue: 2 },
    ]);

    // W/U x2 x4 copies => 4 W + 4 U; B/P x2 => 2 B; 2/G x2 => 2 G; C x1 => 1 C
    expect(summary.totalPips).toBe(13);
    expect(summary.pips.map((p) => [p.color, p.count])).toEqual([
      ["W", 4],
      ["U", 4],
      ["B", 2],
      ["G", 2],
      ["C", 1],
    ]);
    expect(formatPipCount(4)).toBe("4");
    expect(formatPipCount(2.5)).toBe("2.5");
  });

  test("handles all-lands and empty sections without NaN", () => {
    const empty = computeManaCurve([]);
    expect(empty.totalCards).toBe(0);
    expect(empty.averageManaValue).toBeNull();
    expect(empty.maxBucketTotal).toBe(1);
    expect(empty.pips).toEqual([]);

    const landsOnly = computeManaCurve([
      { quantity: "17", subLabel: "Basic Land — Island", cost: [], manaValue: 0 },
    ]);
    expect(landsOnly.landCount).toBe(17);
    expect(landsOnly.spellCount).toBe(0);
    expect(landsOnly.averageManaValue).toBeNull();
    expect(landsOnly.pips).toEqual([]);
  });

  test("entryCurveBucketIndex returns null for lands and valid bucket for spells", () => {
    expect(entryCurveBucketIndex({ subLabel: "Basic Land — Swamp", manaValue: 0 })).toBeNull();
    expect(entryCurveBucketIndex({ subLabel: "Artifact", manaValue: 0, cost: ["0"] })).toBe(0);
    expect(entryCurveBucketIndex({ subLabel: "Instant", cost: ["1", "R"] })).toBe(1);
    expect(entryCurveBucketIndex({ subLabel: "Creature — Eldrazi", manaValue: 10 })).toBe(5);
  });
});
