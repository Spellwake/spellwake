import { describe, expect, test } from "bun:test";
import {
  listingFilterCount,
  listingName,
  matchListings,
  NEUTRAL_LISTING_QUERY,
  nextSelection,
  sortListings,
  termsProblems,
  type Listing,
  type ListingCard,
  type ListingItem,
  type ListingQuery,
} from "../market/listing-sources";
import { compareListingItems } from "../routes/market/order-draft";

const card = (name: string, extra: Partial<ListingCard> = {}): ListingCard => ({
  kind: "card",
  cardId: name,
  name,
  setCode: "M11",
  setName: "Magic 2011",
  number: null,
  finish: "Nonfoil",
  rarity: "common",
  faceUrl: null,
  artUrl: null,
  type: "Instant",
  rules: null,
  manaValue: 1,
  colors: ["R"],
  identity: ["R"],
  legality: { modern: "legal" },
  ...extra,
});
const listing = (
  id: string,
  item: Listing["item"],
  total: number,
  extra: Partial<Listing> = {},
): Listing => ({
  id,
  revision: "1",
  item,
  quantity: 1,
  total,
  totalText: String(total),
  seller: { id: "mira", name: "Mira" },
  isMine: false,
  listedAt: null,
  ...extra,
});
const pack = {
  kind: "pack",
  product: "Foundations Play Booster",
  setName: "Foundations",
  setCode: "FDN",
} as const;
const market = [
  listing("a", card("Lightning Bolt"), 500, { listedAt: 3 }),
  listing(
    "b",
    card("Counterspell", { colors: ["U"], identity: ["U"], finish: "Foil" }),
    350,
    { listedAt: 2 },
  ),
  listing("c", pack, 6000, { listedAt: 1 }),
  listing("d", card("Sol Ring", { colors: [], identity: [] }), 700, {
    isMine: true,
    listedAt: 4,
  }),
];
const query = (patch: Partial<ListingQuery>): ListingQuery => ({
  ...NEUTRAL_LISTING_QUERY,
  ...patch,
});
const ids = (listings: readonly Listing[]) => listings.map((l) => l.id);

describe("matching listings", () => {
  test("card-only filters apply when Cards is chosen and never hide sealed when Sealed is chosen", () => {
    const red = query({ colors: ["R"], finish: "traditional", manaMin: 3 });
    expect(ids(matchListings(market, { ...red, kind: "sealed" }))).toEqual([
      "c",
    ]);
    expect(ids(matchListings(market, { ...red, kind: "cards" }))).toEqual([]);
  });

  test("Cards applies colour, finish and colourless as Collection does", () => {
    expect(
      ids(matchListings(market, query({ kind: "cards", colors: ["U"] }))),
    ).toEqual(["b"]);
    expect(
      ids(matchListings(market, query({ kind: "cards", finish: "traditional" }))),
    ).toEqual(["b"]);
    expect(
      ids(matchListings(market, query({ kind: "cards", colorless: true }))),
    ).toEqual(["d"]);
  });

  test("search matches names, set names and set codes", () => {
    expect(ids(matchListings(market, query({ search: "fdn" })))).toEqual(["c"]);
    expect(
      ids(
        matchListings(
          market,
          query({ search: "magic 2011", sort: "name-asc" }),
        ),
      ),
    ).toEqual(["b", "a", "d"]);
  });

  test("the price range is inclusive and applies to every kind", () => {
    expect(
      ids(
        matchListings(
          market,
          query({ priceMin: 350, priceMax: 500, sort: "price-asc" }),
        ),
      ),
    ).toEqual(["b", "a"]);
  });

  test("toggling Universes Beyond off hides UB cards and UB sealed products while keeping non-UB items", () => {
    const withUb = [
      ...market,
      listing(
        "ub",
        card("The One Ring", {
          setCode: "LTR",
          setName: "Tales of Middle-earth",
          colors: [],
          identity: [],
          isUniversesBeyond: true,
        }),
        4000,
      ),
      listing(
        "ub-pack",
        {
          kind: "pack",
          product: "Final Fantasy Play Booster",
          setName: "Final Fantasy",
          setCode: "FIN",
        },
        500,
      ),
    ];
    expect(
      ids(matchListings(withUb, query({ includeUniversesBeyond: false }))),
    ).toEqual(["d", "a", "b", "c"]);
    expect(
      ids(
        matchListings(
          withUb,
          query({ kind: "cards", includeUniversesBeyond: false }),
        ),
      ),
    ).toEqual(["d", "a", "b"]);
    expect(
      ids(
        matchListings(
          withUb,
          query({ kind: "play_booster", includeUniversesBeyond: false }),
        ),
      ),
    ).toEqual(["c"]);
  });
});

describe("ordering and selection", () => {
  test("sorts break ties by name, then identity, so the order is stable", () => {
    const tied = [
      listing("z", card("Opt"), 100),
      listing("y", card("Opt"), 100),
      listing("x", card("Abrade"), 100),
    ];
    expect(ids(sortListings(tied, "price-asc"))).toEqual(["x", "y", "z"]);
    expect(ids(sortListings(market, "newest"))).toEqual(["d", "a", "b", "c"]);
    expect(ids(sortListings(market, "price-desc"))).toEqual([
      "c",
      "d",
      "a",
      "b",
    ]);
  });

  test("a removed listing hands selection to the next, then the previous, then none", () => {
    const shown = market.slice(0, 3);
    expect(nextSelection(shown, "a")).toBe("b");
    expect(nextSelection(shown, "c")).toBe("b");
    expect(nextSelection([market[0]!], "a")).toBeNull();
  });

  test("the Filters count includes card facets for All products and Cards, and UB + Set + Price for sealed", () => {
    const filters = query({
      sets: ["M11"],
      colors: ["R"],
      includeUniversesBeyond: false,
      priceMax: 600,
    });
    expect(listingFilterCount(filters)).toBe(4);
    expect(listingFilterCount({ ...filters, kind: "cards" })).toBe(4);
    expect(listingFilterCount({ ...filters, kind: "play_booster" })).toBe(3);
  });
});

describe("listing terms", () => {
  test("quantity is a whole number from one to what is available; the total a whole number above zero", () => {
    expect(termsProblems("4", "500", 4)).toEqual({
      quantity: null,
      total: null,
    });
    expect(termsProblems("5", "0", 4)).toEqual({
      quantity: "Only 4 available.",
      total: "Enter a whole number above 0.",
    });
    expect(termsProblems("1.5", "", 4).quantity).toBe(
      "Enter a whole number above 0.",
    );
  });
});

describe("market picker ordering", () => {
  test("groups single cards before sealed products and sorts alphabetically within each group", () => {
    const items: ListingItem[] = [
      {
        kind: "pack",
        product: "Aetherdrift Play Booster",
        setName: "Aetherdrift",
        setCode: "DFT",
      },
      card("Zurgo Bellstriker"),
      pack,
      card("Ajani's Pridemate"),
      card("Lightning Bolt", { finish: "Foil" }),
      card("Lightning Bolt", { finish: "Nonfoil" }),
    ];

    const sorted = [...items].sort(compareListingItems);
    expect(sorted.map((item) => `${item.kind}:${listingName(item)}`)).toEqual([
      "card:Ajani's Pridemate",
      "card:Lightning Bolt",
      "card:Lightning Bolt",
      "card:Zurgo Bellstriker",
      "pack:Aetherdrift Play Booster",
      "pack:Foundations Play Booster",
    ]);
    expect((sorted[1] as ListingCard).finish).toBe("Foil");
    expect((sorted[2] as ListingCard).finish).toBe("Nonfoil");
  });
});
