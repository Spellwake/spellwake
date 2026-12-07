import { describe, expect, test } from "bun:test";
import {
  competitionPlaces,
  highestSeasonPayout,
  progressOf,
  recordLong,
  recordShort,
  rewardOf,
  seasonCodeOf,
  seasonOf,
  tierOf,
} from "../league/league-sources";

const record = (wins: number, losses: number, draws = 0) => ({
  wins,
  losses,
  draws,
});

describe("ranks (hybrid-ladder-v1)", () => {
  test("tiers follow hybrid-ladder-v1 bounds", () => {
    expect(
      [0, 1149, 1150, 1300, 1450, 1600, 1699, 1700, 2400].map(
        (rating) => tierOf(rating).name,
      ),
    ).toEqual([
      "Bronze",
      "Bronze",
      "Silver",
      "Gold",
      "Platinum",
      "Diamond",
      "Diamond",
      "Mythic",
      "Mythic",
    ]);
  });

  test("progress spans the hybrid tier, so a starting rating is not empty", () => {
    expect(progressOf(1000)).toEqual({
      highest: false,
      lowerBound: 0,
      nextBound: 1150,
      label: "150 to Silver",
    });
    expect(progressOf(1240).label).toBe("60 to Gold");
    expect(progressOf(1620).label).toBe("80 to Mythic");
    expect(progressOf(2040)).toEqual({
      highest: true,
      label: "Mythic Elo Leaderboard",
    });
  });

  test("season rewards match hybrid-ladder-v1 peak payouts and match minimums", () => {
    // Bronze-Gold require >= 5 matches
    expect(rewardOf(1040, record(2, 2))).toBeNull();
    expect(rewardOf(1040, record(3, 2))).toBe(500);
    expect(rewardOf(1240, record(3, 2))).toBe(1500);
    expect(rewardOf(1320, record(4, 1))).toBe(3000);
    // Platinum-Mythic require >= 15 matches (5-14 matches qualify at Gold floor = 3,000)
    expect(rewardOf(1480, record(10, 4))).toBe(3000);
    expect(rewardOf(1480, record(10, 5))).toBe(5000);
    expect(rewardOf(1650, record(10, 5))).toBe(7500);
    expect(rewardOf(2040, record(12, 7, 1))).toBe(12000);
    expect(rewardOf(1120, record(0, 0))).toBeNull();
  });

  test("highestSeasonPayout selects single peak format and splits 40% instant / 60% close", () => {
    const peak = highestSeasonPayout([
      {
        format: { id: "modern", name: "Modern" },
        rating: 1240,
        record: record(12, 8),
      },
      {
        format: { id: "legacy", name: "Legacy" },
        rating: 1820,
        record: record(24, 16),
      },
    ]);
    expect(peak).toMatchObject({
      formatName: "Legacy",
      totalCoins: 12000,
      instantCoins: 4800,
      seasonCloseCoins: 7200,
    });
  });

  test("records read in words and in short, with draws only when there are any", () => {
    expect(recordLong(record(12, 7, 1))).toBe("12 wins · 7 losses · 1 draw");
    expect(recordLong(record(1, 1))).toBe("1 win · 1 loss");
    expect(recordLong(record(0, 0))).toBe("No matches");
    expect(recordShort(record(40, 12))).toBe("40–12");
    expect(recordShort(record(42, 19, 1))).toBe("42–19–1");
  });

  test("the season is the UTC quarter", () => {
    expect(seasonOf(new Date("2026-11-22T12:00:00Z"))).toEqual({
      label: "26-Q4",
      ends: "Jan 1",
      endAt: "2027-01-01T00:00:00.000Z",
    });
    expect(seasonOf(new Date("2027-02-28T23:59:59Z"))).toEqual({
      label: "27-Q1",
      ends: "Apr 1",
      endAt: "2027-04-01T00:00:00.000Z",
    });
    expect(
      [
        seasonCodeOf(new Date("2027-04-01T00:00:00Z")),
        seasonCodeOf(new Date("2026-10-01T00:00:00Z")),
        seasonCodeOf(new Date("2027-01-01T00:00:00Z")),
      ].sort(),
    ).toEqual(["26-Q4", "27-Q1", "27-Q2"]);
  });
});

describe("standings", () => {
  test("equal ratings share a place and the next place skips", () => {
    expect(competitionPlaces([2240, 2240, 1420, 1420, 1420, 1000])).toEqual([
      1, 1, 3, 3, 3, 6,
    ]);
  });
});
