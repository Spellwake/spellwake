import { describe, expect, it } from "bun:test";
import {
  parseCubeCobraList,
  suggestLimitedBasicLands,
  validateLimitedDeckList,
} from "./cube-importer";

describe("cube-importer", () => {
  it("parses CubeCobra exports, preserves split/DFC names, strips foil/set tags and 0-qty lines", () => {
    const lines = [
      "# Spellwake Vintage Cube",
      "// Section header",
      "0 Sol Ring",
      "0x Mana Crypt",
      "1x Fire // Ice (MH2) 290 *F*",
      "1 Fable of the Mirror-Breaker // Reflection of Kiki-Jiki (NEO) 141 *E* [Ramp]",
    ];
    for (let i = 0; i < 358; i += 1) {
      lines.push(`1x Cube Card ${i} (MH3) ${i}`);
    }
    const result = parseCubeCobraList(lines.join("\n"));
    expect(result.valid).toBe(true);
    expect(result.totalCount).toBe(360);
    expect(result.duplicateCount).toBe(0);
    expect(result.maxSupportedSeats).toBe(8);
    expect(result.cards[0]).toBe("Fire // Ice");
    expect(result.cards[1]).toBe(
      "Fable of the Mirror-Breaker // Reflection of Kiki-Jiki",
    );

    const tiny = parseCubeCobraList("Sol Ring\nLightning Bolt");
    expect(tiny.valid).toBe(false);
    expect(tiny.warnings.length).toBeGreaterThan(0);

    const forgeAndXmage = parseCubeCobraList(
      [
        "[metadata]",
        "name=Foundations Student Cube",
        "[Main]",
        "1 Healer's Hawk|FDN",
        "1 [FDN:730] Hinterland Sanctifier",
        "[Maybeboard]",
        "1 Ignored Card|FDN",
      ].join("\n"),
    );
    expect(forgeAndXmage.cards).toEqual([
      "Healer's Hawk",
      "Hinterland Sanctifier",
    ]);
  });

  it("validates 40-card Limited decks and fails closed on NaN or prototype-key pools", () => {
    const pool: Record<string, number> = { bolt: 2, guide: 1, bad: Number.NaN };
    const good = validateLimitedDeckList(pool, [
      { cardId: "bolt", name: "Lightning Bolt", quantity: 2 },
      { cardId: "guide", name: "Goblin Guide", quantity: 1 },
      { cardId: "basic-mtn", name: "Mountain", quantity: 37 },
    ]);
    expect(good.valid).toBe(true);
    expect(good.mainCount).toBe(40);

    const bad = validateLimitedDeckList(pool, [
      { cardId: "bolt", name: "Lightning Bolt", quantity: 3 },
      { cardId: "basic-mtn", name: "Mountain", quantity: 37 },
    ]);
    expect(bad.valid).toBe(false);
    expect(bad.errors[0]).toContain("only has 2");

    // NaN pool entry and inherited Object.prototype keys must fail closed (available = 0).
    const protoBypass = validateLimitedDeckList(pool, [
      { cardId: "toString", name: "Proto Card", quantity: 1 },
      { cardId: "bad", name: "NaN Card", quantity: 1 },
      { cardId: "basic-mtn", name: "Mountain", quantity: 38 },
    ]);
    expect(protoBypass.valid).toBe(false);
    expect(protoBypass.errors.length).toBe(2);

    // NaN minimumMainCards falls back to 40 rather than validating an empty deck.
    const nanMin = validateLimitedDeckList(pool, [], Number.NaN);
    expect(nanMin.valid).toBe(false);
    expect(nanMin.minimumRequired).toBe(40);
  });

  it("suggests proportional basic lands safely across normal, zero, and NaN inputs", () => {
    const lands = suggestLimitedBasicLands({ U: 12, R: 18, W: 5 }, 17);
    const total =
      lands.Plains + lands.Island + lands.Swamp + lands.Mountain + lands.Forest;
    expect(total).toBe(17);
    expect(lands.Mountain).toBeGreaterThan(lands.Island);
    expect(lands.Island).toBeGreaterThan(lands.Plains);
    expect(lands.Swamp).toBe(0);

    expect(suggestLimitedBasicLands({ U: Number.NaN }, 17)).toEqual({
      Plains: 0,
      Island: 0,
      Swamp: 0,
      Mountain: 0,
      Forest: 0,
    });
    expect(suggestLimitedBasicLands({ U: 10 }, 0)).toEqual({
      Plains: 0,
      Island: 0,
      Swamp: 0,
      Mountain: 0,
      Forest: 0,
    });
  });
});
