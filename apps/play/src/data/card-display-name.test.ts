import { describe, expect, test } from "bun:test";
import { resolveCardDisplayName } from "./card-display-name";

describe("resolveCardDisplayName", () => {
  test("returns canonical Oracle name when no flavor name is provided", () => {
    expect(resolveCardDisplayName("Lightning Bolt")).toEqual({
      primary: "Lightning Bolt",
      oracleSubtitle: null,
      inlineText: "Lightning Bolt",
    });
    expect(resolveCardDisplayName("Lightning Bolt", null)).toEqual({
      primary: "Lightning Bolt",
      oracleSubtitle: null,
      inlineText: "Lightning Bolt",
    });
    expect(resolveCardDisplayName("Lightning Bolt", "   ")).toEqual({
      primary: "Lightning Bolt",
      oracleSubtitle: null,
      inlineText: "Lightning Bolt",
    });
  });

  test("avoids duplicate parenthetical when flavor name matches Oracle name case-insensitively", () => {
    expect(resolveCardDisplayName("Sol Ring", "sol ring")).toEqual({
      primary: "Sol Ring",
      oracleSubtitle: null,
      inlineText: "Sol Ring",
    });
  });

  test("returns printing flavor name as primary with canonical Oracle subtitle", () => {
    expect(
      resolveCardDisplayName(
        "Zilortha, Strength Incarnate",
        "Godzilla, King of the Monsters",
      ),
    ).toEqual({
      primary: "Godzilla, King of the Monsters",
      oracleSubtitle: "Zilortha, Strength Incarnate",
      inlineText:
        "Godzilla, King of the Monsters (Zilortha, Strength Incarnate)",
    });
  });

  test("handles Universes Within alternate printing names identically", () => {
    expect(
      resolveCardDisplayName("Cecily, Haunted Mage", "Eleven, the Mage"),
    ).toEqual({
      primary: "Eleven, the Mage",
      oracleSubtitle: "Cecily, Haunted Mage",
      inlineText: "Eleven, the Mage (Cecily, Haunted Mage)",
    });
  });
});
