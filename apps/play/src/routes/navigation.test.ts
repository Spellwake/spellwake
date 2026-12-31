import { describe, expect, test } from "bun:test";
import { formatPageTitle, pageTitleFor } from "./page-title";

describe("pageTitleFor & formatPageTitle", () => {
  test("formats specific page/item title first and brand second", () => {
    expect(formatPageTitle("GW Foundations")).toBe("GW Foundations \u2013 Spellwake");
    expect(formatPageTitle("  Selesnya Counters  ")).toBe("Selesnya Counters \u2013 Spellwake");
    expect(formatPageTitle("")).toBe("Spellwake");
    expect(formatPageTitle(null)).toBe("Spellwake");
  });

  test("resolves sub-sections and builder fallbacks with specific page first", () => {
    expect(pageTitleFor("/collection/decks")).toBe("Decks \u2013 Spellwake");
    expect(pageTitleFor("/collection/cards")).toBe("Cards \u2013 Spellwake");
    expect(pageTitleFor("/collection/packs")).toBe("Packs \u2013 Spellwake");
    expect(pageTitleFor("/open-play/formats")).toBe("Formats \u2013 Spellwake");
    expect(pageTitleFor("/open-play/custom-cards")).toBe("Custom Cards \u2013 Spellwake");
    expect(pageTitleFor("/open-play/custom-cards/new")).toBe("New Custom Card \u2013 Spellwake");
    expect(pageTitleFor("/open-play/custom-cards/abc")).toBe("Custom Card \u2013 Spellwake");
    expect(pageTitleFor("/market/my-market")).toBe("My Activity \u2013 Spellwake");
    expect(pageTitleFor("/league/ranking")).toBe("Ranking \u2013 Spellwake");
    expect(pageTitleFor("/decks/new")).toBe("New Deck \u2013 Spellwake");
    expect(pageTitleFor("/decks/deck-1")).toBe("Deck Builder \u2013 Spellwake");
    expect(pageTitleFor("/cubes/new")).toBe("New Cube \u2013 Spellwake");
    expect(pageTitleFor("/cubes/cube-1")).toBe("Cube Builder \u2013 Spellwake");
    expect(pageTitleFor("/events/ev-1")).toBe("Table \u2013 Spellwake");
    expect(pageTitleFor("/events/ev-1/draft")).toBe("Draft \u2013 Spellwake");
    expect(pageTitleFor("/events/ev-1/deckbuild")).toBe("Deckbuild \u2013 Spellwake");
    expect(pageTitleFor("/events/ev-1/hub")).toBe("Event \u2013 Spellwake");
    expect(pageTitleFor("/collection/trade/p-1")).toBe("Trade \u2013 Spellwake");
    expect(pageTitleFor("/sign-in")).toBe("Sign In \u2013 Spellwake");
    expect(pageTitleFor("/sign-up")).toBe("Sign Up \u2013 Spellwake");
    expect(pageTitleFor("/collection/decks", true)).toBe("Sign In \u2013 Spellwake");
    expect(pageTitleFor("/collection/decks", true, true)).toBe("Reconnecting \u2013 Spellwake");
    expect(pageTitleFor("/crucible")).toBe("Crucible \u2013 Where worlds collide");
    expect(pageTitleFor("/privacy")).toBe("Privacy Policy \u2013 Spellwake");
  });
});
