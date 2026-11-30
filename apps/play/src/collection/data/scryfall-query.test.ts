import { describe, expect, test } from "bun:test";
import { matchCards, NEUTRAL_QUERY, type OwnedCard } from "../card-sources";
import { matchesScryfallQuery, parseScryfallQuery } from "../scryfall-query";

const CARDS: OwnedCard[] = [
  {
    id: "1",
    name: "Goblin Guide",
    copies: 4,
    type: "Creature — Goblin Scout",
    rules: "Haste. Whenever Goblin Guide attacks, defending player reveals the top card of their library.",
    manaValue: 1,
    colors: ["R"],
    identity: ["R"],
    power: "2",
    toughness: "2",
    isGameChanger: false,
    isUniversesBeyond: false,
    legality: { modern: "legal", "pre-fire-modern": "legal", standard: "not_legal" },
    printings: [
      {
        id: "p1",
        setCode: "ZEN",
        setName: "Zendikar",
        number: "126",
        finish: "Nonfoil",
        rarity: "rare",
        copies: 4,
        faceUrl: null,
        backUrl: null,
        isUniversesBeyond: false,
      },
    ],
  },
  {
    id: "2",
    name: "The One Ring",
    copies: 1,
    type: "Legendary Artifact",
    rules: "Indestructible. Protection from everything. Tap: Draw a card for each burden counter.",
    manaValue: 4,
    colors: [],
    identity: [],
    isGameChanger: true,
    isUniversesBeyond: true,
    legality: { modern: "banned", legacy: "legal", commander: "legal" },
    printings: [
      {
        id: "p2",
        setCode: "LTR",
        setName: "The Lord of the Rings",
        number: "246",
        finish: "Foil",
        rarity: "mythic",
        copies: 1,
        faceUrl: null,
        backUrl: null,
        isUniversesBeyond: true,
      },
    ],
  },
  {
    id: "3",
    name: "Gaea's Cradle",
    copies: 1,
    type: "Legendary Land",
    rules: "{T}: Add {G} for each creature you control.",
    manaValue: 0,
    colors: [],
    identity: ["G"],
    power: "",
    toughness: "",
    isGameChanger: true,
    isUniversesBeyond: false,
    legality: { legacy: "legal", commander: "legal", premodern: "legal" },
    printings: [
      {
        id: "p3",
        setCode: "USG",
        setName: "Urza's Saga",
        number: "321",
        finish: "Nonfoil",
        rarity: "rare",
        copies: 1,
        faceUrl: null,
        backUrl: null,
        isUniversesBeyond: false,
      },
    ],
  },
  {
    id: "4",
    name: "Sol Ring",
    copies: 2,
    type: "Artifact",
    rules: "{T}: Add {C}{C}.",
    manaValue: 1,
    colors: [],
    identity: [],
    isGameChanger: false,
    isUniversesBeyond: true, // card has a UB printing, plus a non-UB printing
    legality: { commander: "legal", vintage: "restricted" },
    printings: [
      {
        id: "p4-cmm",
        setCode: "CMM",
        setName: "Commander Masters",
        number: "410",
        finish: "Nonfoil",
        rarity: "uncommon",
        copies: 1,
        faceUrl: null,
        backUrl: null,
        isUniversesBeyond: false,
      },
      {
        id: "p4-ltr",
        setCode: "LTR",
        setName: "The Lord of the Rings",
        number: "249",
        finish: "Foil",
        rarity: "uncommon",
        copies: 1,
        faceUrl: null,
        backUrl: null,
        isUniversesBeyond: true,
      },
    ],
  },
];

const find = (q: string) =>
  matchCards(CARDS, { ...NEUTRAL_QUERY, search: q }).map((m) => m.card.name);

describe("scryfall-query", () => {
  test("parses core Scryfall operators, negation, grouping, OR, is:ub, is:foil, and is:gamechanger", () => {
    expect(find("t:goblin mv<=2 c:r")).toEqual(["Goblin Guide"]);
    expect(find('(t:goblin OR t:land) mv<=1')).toEqual([
      "Gaea's Cradle",
      "Goblin Guide",
    ]);
    expect(find('o:"draw a card"')).toEqual(["The One Ring"]);
    expect(find("is:gamechanger")).toEqual(["Gaea's Cradle", "The One Ring"]);
    expect(find("f:pre-fire-modern r>=rare")).toEqual(["Goblin Guide"]);
    expect(find("pow>=2 tou=2")).toEqual(["Goblin Guide"]);
  });

  test("handles apostrophes in card names, is:foil vs Nonfoil, multi-printing is:ub, empty numeric terms, !=, and stray parens", () => {
    // Apostrophes inside card names never corrupt OR / parens / trailing filters.
    expect(find("Gaea's Cradle t:land")).toEqual(["Gaea's Cradle"]);
    expect(find("Gaea's Cradle OR Goblin Guide")).toEqual([
      "Gaea's Cradle",
      "Goblin Guide",
    ]);

    // is:foil excludes Nonfoil printings.
    expect(find("is:foil")).toEqual(["Sol Ring", "The One Ring"]);
    expect(find("-is:foil s:zen")).toEqual(["Goblin Guide"]);

    // Multi-printing reprint (Sol Ring): printing.isUniversesBeyond takes precedence over card flag.
    const solNonUb = matchCards(CARDS, {
      ...NEUTRAL_QUERY,
      search: "Sol Ring -is:ub",
    });
    expect(solNonUb).toHaveLength(1);
    expect(solNonUb[0]?.printing.setCode).toBe("CMM");

    const solUb = matchCards(CARDS, {
      ...NEUTRAL_QUERY,
      search: "Sol Ring is:ub",
    });
    expect(solUb).toHaveLength(1);
    expect(solUb[0]?.printing.setCode).toBe("LTR");

    expect(find("Sol Ring is:ub s:cmm")).toEqual([]);

    // Empty numeric operands never coerce to 0.
    expect(find("mv:")).toEqual([]);
    expect(find("pow:")).toEqual([]);

    // != negates cleanly on text/set/is fields; relational ops reject colorless/multicolor abuse.
    expect(find("t!=land s:zen")).toEqual(["Goblin Guide"]);
    expect(find("is!=ub s:cmm")).toEqual(["Sol Ring"]);
    expect(
      matchesScryfallQuery(
        parseScryfallQuery("c>c"),
        CARDS[1]!,
        CARDS[1]!.printings[0]!,
      ),
    ).toBe(false);

    // Unmatched parens, empty parens, or leading OR never drop subsequent terms.
    expect(find("() t:goblin")).toEqual(["Goblin Guide"]);
    expect(find("OR t:goblin")).toEqual(["Goblin Guide"]);
    expect(find("t:goblin ) mv=1")).toEqual(["Goblin Guide"]);
  });
});
