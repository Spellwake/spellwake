import { expect, test } from "bun:test";
import { crucibleCardListUrl } from "./crucible-card-list";

const banlist = { revision: "v1", effectiveAt: "2026-12-13T00:00:00Z" };

test("Crucible links to one Scryfall result per card across the active sets", () => {
  const url = new URL(
    crucibleCardListUrl({
      activeSetCodes: ["THS", "M12"],
      banlist: { ...banlist, entries: [] },
    }),
  );
  expect(url.origin + url.pathname).toBe("https://scryfall.com/search");
  expect(url.searchParams.get("unique")).toBe("cards");
  expect(url.searchParams.get("q")).toBe("(set:THS or set:M12)");
});

test("exact-name bans apply to the entire set group", () => {
  const url = new URL(
    crucibleCardListUrl({
      activeSetCodes: ["THS", "LRW"],
      banlist: {
        ...banlist,
        entries: [
          { cardName: "Nykthos, Shrine to Nyx", reason: "Test" },
          { cardName: "Gaddock Teeg", reason: "Test" },
        ],
      },
    }),
  );
  expect(url.searchParams.get("q")).toBe(
    '(set:THS or set:LRW) -!"Nykthos, Shrine to Nyx" -!"Gaddock Teeg"',
  );
});
