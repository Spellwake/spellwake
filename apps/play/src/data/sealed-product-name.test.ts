import { describe, expect, test } from "bun:test";
import { stripLeadingSetName } from "./sealed-product-name";

describe("stripLeadingSetName", () => {
  test("strips leading set name from booster and sealed product names", () => {
    expect(
      stripLeadingSetName("Shards of Alara", "Shards of Alara Draft Booster"),
    ).toBe("Draft Booster");
    expect(
      stripLeadingSetName("Foundations", "Foundations Play Booster"),
    ).toBe("Play Booster");
    expect(
      stripLeadingSetName("Foundations", "Foundations - Collector Booster"),
    ).toBe("Collector Booster");
    expect(
      stripLeadingSetName("Foundations", "Foundations: Bundle"),
    ).toBe("Bundle");
  });

  test("preserves product names that do not start with the set name", () => {
    expect(stripLeadingSetName("Star Trek", "Welcome Deck Green")).toBe(
      "Welcome Deck Green",
    );
    expect(stripLeadingSetName("Foundations", "Starter Collection")).toBe(
      "Starter Collection",
    );
  });

  test("matches case-insensitively and guards word boundaries and exact matches", () => {
    expect(
      stripLeadingSetName("shards of alara", "Shards of Alara Draft Booster"),
    ).toBe("Draft Booster");
    expect(stripLeadingSetName("Foundations", "Foundations")).toBe(
      "Foundations",
    );
    expect(stripLeadingSetName("Ice", "Iceberg Booster")).toBe(
      "Iceberg Booster",
    );
  });
});
