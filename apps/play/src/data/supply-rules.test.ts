import { describe, expect, test } from "bun:test";
import {
  ballotDates,
  boughtMessage,
  classifyBallotBucket,
  isCollectibleSupplySet,
  matchTiles,
  quantityProblem,
  shortDate,
  tileAvailability,
  type QuoteTerms,
  type SupplyTile,
} from "../market/supply-sources";
import { seasonCodeOf } from "../league/league-sources";

const terms = (remaining: number, total: number | null): QuoteTerms => ({
  quantity: 1,
  remaining,
  total,
  policyId: "p",
  revision: "1",
  totalText: total === null ? null : String(total),
});
const product = (
  id: string,
  setName: string,
  code: string,
  quote: QuoteTerms | null,
  quoteState: "checking" | "ready" | "failed" = "ready",
): SupplyTile => ({
  kind: "product",
  id,
  setId: `set-${code}`,
  setName,
  setCode: code,
  product: "Play Booster",
  fullName: `${setName} Play Booster`,
  quote,
  quoteState,
});
const tiles: SupplyTile[] = [
  product("fdn", "Foundations", "FDN", terms(420, 1000)),
  product("dsk", "Duskmourn", "DSK", terms(0, null)),
  product("mh3", "Modern Horizons 3", "MH3", null, "checking"),
  {
    kind: "set",
    id: "p15a",
    setName: "15th Anniversary Cards",
    setCode: "P15A",
  },
];
const ids = (list: readonly SupplyTile[]) => list.map((tile) => tile.id);

describe("the supply gallery", () => {
  test("an unknown quote is checking, and unstocked sets share the unified sold-out status", () => {
    expect(tiles.map(tileAvailability)).toEqual([
      "available",
      "sold-out",
      "checking",
      "sold-out",
    ]);
    expect(ids(matchTiles(tiles, "", "sold-out"))).toEqual(["dsk", "p15a"]);
  });

  test("search matches set names, codes and product names", () => {
    expect(ids(matchTiles(tiles, "p15a", "all"))).toEqual(["p15a"]);
    expect(ids(matchTiles(tiles, "horizons", "all"))).toEqual(["mh3"]);
    expect(ids(matchTiles(tiles, "play booster", "available"))).toEqual([
      "fdn",
    ]);
  });

  test("excludes non-collectible token, art series, and memorabilia sets from supply", () => {
    expect(isCollectibleSupplySet({ name: "Fallout", setType: "commander" })).toBe(true);
    expect(isCollectibleSupplySet({ name: "Foundations", setType: null })).toBe(true);
    expect(isCollectibleSupplySet({ name: "Fallout Tokens", setType: "token" })).toBe(false);
    expect(isCollectibleSupplySet({ name: "Fallout Tokens", setType: null })).toBe(false);
    expect(isCollectibleSupplySet({ name: "Foundations Art Series", setType: null })).toBe(false);
    expect(isCollectibleSupplySet({ name: "Jumpstart Front Cards", setType: "memorabilia" })).toBe(false);
  });

  test("toggling Universes Beyond off hides UB sets and sealed products in supply", () => {
    const withUb: SupplyTile[] = [
      ...tiles,
      product("fin", "Final Fantasy", "FIN", terms(100, 500)),
      {
        kind: "set",
        id: "who",
        setName: "Doctor Who",
        setCode: "WHO",
      },
    ];
    expect(ids(matchTiles(withUb, "", "all", "all", true))).toEqual([
      "fdn",
      "dsk",
      "mh3",
      "p15a",
      "fin",
      "who",
    ]);
    expect(ids(matchTiles(withUb, "", "all", "all", false))).toEqual([
      "fdn",
      "dsk",
      "mh3",
      "p15a",
    ]);
  });
});

describe("buying packs", () => {
  test("a quantity is a whole number from 1 to 20", () => {
    expect(quantityProblem("1")).toBeNull();
    expect(quantityProblem("20")).toBeNull();
    for (const text of ["0", "21", "1.5", "", "-2"])
      expect(quantityProblem(text)).toBe(
        "Enter a whole number from 1 to 20.",
      );
  });

  test("the toast names the packs bought", () => {
    expect(boughtMessage("Foundations", 1)).toBe("Purchased 1x Foundations pack.");
    expect(boughtMessage("Bloomburrow", 3)).toBe("Purchased 3x Bloomburrow packs.");
  });
});

describe("the vote's dates", () => {
  test("a vote closes 168 hours before the next UTC quarter", () => {
    const { closes, nextDrop } = ballotDates(new Date("2026-11-22T12:00:00Z"));
    expect(shortDate(nextDrop)).toBe("Jan 1");
    expect(shortDate(closes)).toBe("Dec 25");
    expect(nextDrop.getUTCFullYear()).toBe(2027);
    expect(
      shortDate(ballotDates(new Date("2027-02-10T00:00:00Z")).closes),
    ).toBe("Mar 25");
    expect(seasonCodeOf(nextDrop)).toBe("27-Q1");
    expect(seasonCodeOf(ballotDates(new Date("2027-02-10T00:00:00Z")).nextDrop)).toBe("27-Q2");
    expect(seasonCodeOf(ballotDates(new Date("2027-05-10T00:00:00Z")).nextDrop)).toBe("27-Q3");
    expect(seasonCodeOf(ballotDates(new Date("2027-08-10T00:00:00Z")).nextDrop)).toBe("27-Q4");
    const refDate = new Date("2026-12-04T00:00:00Z");
    expect(classifyBallotBucket("expansion", "2024-08-02", refDate)).toBe("premier");
    expect(classifyBallotBucket("masters", "2023-08-04", refDate)).toBe("supplemental");
    expect(classifyBallotBucket("draft_innovation", "2021-06-18", refDate)).toBe("supplemental");
    expect(classifyBallotBucket("expansion", "2011-09-30", refDate)).toBe("deep_cut");
  });
});
