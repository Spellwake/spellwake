import { describe, expect, test } from "bun:test";
import {
  BALLOT_BUCKET_QUOTAS,
  BALLOT_LIMIT,
  ballotDates,
  boughtMessage,
  classifyBallotBucket,
  findCrucibleAutoDropForDate,
  isCollectibleSupplySet,
  isUpcomingBallotSeason,
  isVotingWindow,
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
  test("the January rollover skips unopened seasons and keeps results until the drop", () => {
    const january = "2027-01-01T00:00:00Z";
    const april = "2027-04-01T00:00:00Z";
    const july = "2027-07-01T00:00:00Z";
    const opens = Date.parse("2027-01-08T00:00:00Z");
    const closes = Date.parse("2027-03-25T00:00:00Z");
    const seasons = [january, april, july];
    for (const now of [Date.parse(january), opens - 1]) {
      expect(seasons.filter((s) => isUpcomingBallotSeason(s, now))).toEqual([]);
      expect(seasons.filter((s) => isVotingWindow(s, now))).toEqual([]);
    }
    for (const now of [opens, closes - 1]) {
      expect(seasons.filter((s) => isUpcomingBallotSeason(s, now))).toEqual([april]);
      expect(seasons.filter((s) => isVotingWindow(s, now))).toEqual([april]);
    }
    expect(isVotingWindow(april, closes)).toBe(false);
    expect(isUpcomingBallotSeason(april, closes)).toBe(true);
    expect(isUpcomingBallotSeason(april, Date.parse(april))).toBe(false);
    expect(isVotingWindow(january, Date.parse("2026-10-08T00:00:00Z"))).toBe(true);
  });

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
    for (const suppType of [
      "masters",
      "draft_innovation",
      "commander",
      "funny",
      "jumpstart",
      "starter",
      "duel_deck",
      "box",
      "from_the_vault",
      "planechase",
      "archenemy",
      "spellbook",
      "premium_deck",
      "arsenal",
    ]) {
      expect(classifyBallotBucket(suppType, "2023-08-04", refDate)).toBe("supplemental");
    }
    expect(classifyBallotBucket("expansion", "2011-09-30", refDate)).toBe("deep_cut");
    // Pinning classification to openedAt prevents a set from jumping Premier -> Deep-Cut mid-ballot.
    expect(
      classifyBallotBucket("expansion", "2021-12-10", new Date("2026-12-04T00:00:00Z")),
    ).toBe("premier");
    expect(
      classifyBallotBucket("expansion", "2021-12-10", new Date("2026-12-15T00:00:00Z")),
    ).toBe("deep_cut");
  });

  test("ballot quotas use 2-2-1 (5 slots) and match published vs TBA Crucible rotation drops", () => {
    expect(BALLOT_LIMIT).toBe(5);
    expect(BALLOT_BUCKET_QUOTAS).toEqual({
      premier: 2,
      supplemental: 2,
      deep_cut: 1,
    });

    const queue = [
      {
        seasonLabel: "Season 3 · Q3 2027",
        effectiveAt: "2027-07-01T00:00:00Z",
        status: "scheduled",
        incomingBlocks: [
          {
            name: "Amonkhet Block",
            sets: [
              { code: "AKH", name: "Amonkhet", releasedAt: "2017-04-28" },
              {
                code: "HOU",
                name: "Hour of Devastation",
                releasedAt: "2017-07-14",
              },
            ],
          },
        ],
      },
      {
        seasonLabel: "Season 4 · Q4 2027",
        effectiveAt: "2027-10-01T00:00:00Z",
        status: "to_be_announced",
        incomingBlocks: [],
      },
    ];

    // No Crucible rotation on Q2 2027 (Season 2 retains the inaugural pool).
    expect(
      findCrucibleAutoDropForDate(queue, new Date("2027-04-01T00:00:00Z")),
    ).toBeNull();

    // Revealed rotation returns the incoming sets and block names.
    expect(
      findCrucibleAutoDropForDate(queue, new Date("2027-07-01T00:00:00Z")),
    ).toEqual({
      seasonLabel: "Season 3 · Q3 2027",
      blockNames: ["Amonkhet Block"],
      sets: [
        {
          code: "AKH",
          name: "Amonkhet",
          blockName: "Amonkhet Block",
          releaseYear: "2017",
        },
        {
          code: "HOU",
          name: "Hour of Devastation",
          blockName: "Amonkhet Block",
          releaseYear: "2017",
        },
      ],
    });

    // Unannounced rotation returns null (nothing extra shown in UI).
    expect(
      findCrucibleAutoDropForDate(queue, new Date("2027-10-01T00:00:00Z")),
    ).toBeNull();

    // Banner hides once a season's drop date has passed (1-week post-drop breather).
    const dropInstant = Date.parse("2027-07-01T00:00:00Z");
    expect(isUpcomingBallotSeason("2027-07-01T00:00:00Z", dropInstant - 1)).toBe(true);
    expect(isUpcomingBallotSeason("2027-07-01T00:00:00Z", dropInstant)).toBe(false);
    expect(isUpcomingBallotSeason("2027-07-01T00:00:00Z", dropInstant + 3 * 86_400_000)).toBe(false);
    expect(isUpcomingBallotSeason(null, dropInstant)).toBe(false);
    expect(isUpcomingBallotSeason(undefined, dropInstant)).toBe(false);
    expect(isUpcomingBallotSeason("not-a-date", dropInstant)).toBe(false);

    // Edge cases: invalid Date, duplicate/lowercase set codes, missing releasedAt.
    expect(findCrucibleAutoDropForDate(queue, new Date("invalid"))).toBeNull();
    expect(
      findCrucibleAutoDropForDate(
        [
          {
            seasonLabel: "Season 6 · Q2 2028",
            effectiveAt: "2028-04-01T00:00:00Z",
            status: "scheduled",
            incomingBlocks: [
              {
                name: "Core Block",
                sets: [
                  { code: " m13 ", name: "Magic 2013", releasedAt: null },
                  { code: "M13", name: "Magic 2013 Duplicate", releasedAt: "2012-07-13" },
                ],
              },
            ],
          },
        ],
        new Date("2028-04-01T00:00:00Z"),
      ),
    ).toEqual({
      seasonLabel: "Season 6 · Q2 2028",
      blockNames: ["Core Block"],
      sets: [
        {
          code: "M13",
          name: "Magic 2013",
          blockName: "Core Block",
          releaseYear: null,
        },
      ],
    });
  });
});
