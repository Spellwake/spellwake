import { describe, expect, it } from "bun:test";
import { normalizeTypeLine, splitTypeLine } from "./type-line";

describe("normalizeTypeLine", () => {
  it("normalizes hyphen, double hyphen, en-dash, em-dash, and minus sign separators", () => {
    expect(normalizeTypeLine("Creature - Human Wizard")).toBe(
      "Creature \u2014 Human Wizard",
    );
    expect(normalizeTypeLine("Creature -- Human Wizard")).toBe(
      "Creature \u2014 Human Wizard",
    );
    expect(normalizeTypeLine("Creature \u2013 Human Wizard")).toBe(
      "Creature \u2014 Human Wizard",
    );
    expect(normalizeTypeLine("Creature \u2014 Human Wizard")).toBe(
      "Creature \u2014 Human Wizard",
    );
    expect(normalizeTypeLine("Creature \u2212 Human Wizard")).toBe(
      "Creature \u2014 Human Wizard",
    );
    expect(normalizeTypeLine("Creature\u2014Drake")).toBe(
      "Creature \u2014 Drake",
    );
    expect(normalizeTypeLine("Creature-Drake")).toBe("Creature \u2014 Drake");
  });

  it("preserves hyphens inside subtypes like Assembly-Worker and Power-Plant", () => {
    expect(normalizeTypeLine("Artifact Creature - Assembly-Worker")).toBe(
      "Artifact Creature \u2014 Assembly-Worker",
    );
    expect(normalizeTypeLine("Artifact Creature \u2013 Assembly-Worker")).toBe(
      "Artifact Creature \u2014 Assembly-Worker",
    );
    expect(normalizeTypeLine("Land - Urza's Power-Plant")).toBe(
      "Land \u2014 Urza's Power-Plant",
    );
  });

  it("leaves plain type lines without subtypes untouched", () => {
    expect(normalizeTypeLine("Instant")).toBe("Instant");
    expect(normalizeTypeLine("Legendary Artifact")).toBe("Legendary Artifact");
    expect(splitTypeLine("Instant")).toEqual(["Instant", null]);
  });
});
