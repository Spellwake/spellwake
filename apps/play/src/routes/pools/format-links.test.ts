import { describe, expect, test } from "bun:test";
import {
  diffFormatRevisions,
  formatCardListUrl,
  publicFormatApiUrl,
  publicFormatPageUrl,
  type FormatRulesLike,
} from "./format-links";

const baseRules: FormatRulesLike = {
  sets: [],
  from: "",
  until: "",
  noUB: false,
  noCommander: false,
  basicLands: true,
  baseName: "Modern",
  allow: [],
  bans: [],
  rarities: [],
};

describe("formatCardListUrl", () => {
  test("translates base format, sets, basic lands, and bans into Scryfall syntax", () => {
    const url = new URL(
      formatCardListUrl({
        ...baseRules,
        baseName: "Commander",
        sets: ["LRW", "SHM", "THS"],
        bans: ["Sol Ring", "Urza’s Saga"],
      }),
    );
    expect(url.origin + url.pathname).toBe("https://scryfall.com/search");
    expect(url.searchParams.get("unique")).toBe("cards");
    expect(url.searchParams.get("q")).toBe(
      `game:paper f:commander (((e:lrw or e:shm or e:ths)) or t:basic) -!"Sol Ring" -!"Urza's Saga"`,
    );
  });

  test("handles All sets with date range, rarity, noUB, and explicit inclusions", () => {
    const url = new URL(
      formatCardListUrl({
        ...baseRules,
        baseName: "Modern",
        until: "2015-12-31",
        rarities: ["common", "uncommon"],
        noUB: true,
        basicLands: false,
        allow: ["Lightning Bolt"],
      }),
    );
    expect(url.searchParams.get("q")).toBe(
      `game:paper f:modern (date<=2015-12-31 (r:common or r:uncommon) -is:ub or !"Lightning Bolt")`,
    );
  });

  test("omits Scryfall format filter for Spellwake-only base formats", () => {
    const url = new URL(
      formatCardListUrl({
        ...baseRules,
        baseName: "Pre-FIRE Modern",
        sets: ["KTK"],
        basicLands: false,
      }),
    );
    expect(url.searchParams.get("q")).toBe("game:paper e:ktk");
  });
});

describe("public format URLs", () => {
  test("builds clean API and webpage URLs", () => {
    expect(publicFormatApiUrl("ab12cd34-1234", "https://api.spellwake.com/")).toBe(
      "https://api.spellwake.com/v1/formats/custom/AB12CD34-1234",
    );
    expect(publicFormatPageUrl("ab12cd34-1234", "https://spellwake.com/")).toBe(
      "https://spellwake.com/formats/AB12CD34-1234",
    );
    expect(publicFormatPageUrl("ab12cd34-1234", "tauri://localhost")).toBe(
      "https://spellwake.com/formats/AB12CD34-1234",
    );
  });
});

describe("diffFormatRevisions", () => {
  test("summarizes added sets, bans, UB toggle, and renames concisely", () => {
    const changes = diffFormatRevisions(
      {
        version: 1,
        name: "Lorwyn Block",
        createdAt: "2026-12-25T00:00:00Z",
        rules: { ...baseRules, baseName: "Commander", sets: ["LRW", "SHM"] },
      },
      {
        version: 2,
        name: "Lorwyn meets Theros",
        createdAt: "2026-12-30T00:00:00Z",
        rules: {
          ...baseRules,
          baseName: "Commander",
          sets: ["LRW", "SHM", "THS"],
          noUB: true,
          bans: ["The One Ring"],
        },
      },
    );
    expect(changes).toEqual([
      { kind: "changed", text: "Renamed to Lorwyn meets Theros" },
      { kind: "added", text: "Added set: THS" },
      { kind: "removed", text: "Excluded Universes Beyond" },
      { kind: "removed", text: "Banned: The One Ring" },
    ]);
  });
});
