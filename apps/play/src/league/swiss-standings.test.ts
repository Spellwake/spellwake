import { describe, expect, it } from "bun:test";
import {
  describeEventEntry,
  describeTrophyKind,
  formatBpsPercent,
  formatSwissRecord,
  formatSwissStandings,
} from "./swiss-standings";

describe("swiss-standings", () => {
  it("formats MTR basis points and sanitizes Swiss standings rows cleanly", () => {
    expect(formatBpsPercent(3333)).toBe("33.33%");
    expect(formatBpsPercent(10_000)).toBe("100.00%");
    expect(formatBpsPercent(Number.NaN)).toBe("0.00%");
    expect(formatSwissRecord(Number.NaN, -3, Number.POSITIVE_INFINITY)).toBe("0-0");

    const rows = formatSwissStandings([
      {
        rank: 1,
        playerId: "p1",
        displayName: "Ari",
        matchPoints: 9,
        wins: 3,
        losses: 0,
        draws: 0,
        omwBps: 6667,
        gwBps: 8571,
        ogwBps: 6111,
        dropped: false,
      },
      {
        rank: 2.9,
        playerId: "p2",
        displayName: "Bryn",
        matchPoints: 4.5,
        wins: 1,
        losses: 1,
        draws: 1,
        omwBps: 5000,
        gwBps: 5000,
        ogwBps: 4500,
        dropped: true,
      },
    ]);
    expect(rows[0]).toEqual({
      playerId: "p1",
      rank: 1,
      displayName: "Ari",
      record: "3-0",
      points: 9,
      omwPercent: "66.67%",
      gwPercent: "85.71%",
      ogwPercent: "61.11%",
      statusLabel: "Active",
    });
    expect(rows[1]?.rank).toBe(2);
    expect(rows[1]?.points).toBe(4);
    expect(rows[1]?.record).toBe("1-1-1");
    expect(rows[1]?.statusLabel).toBe("Dropped");
  });

  it("describes Limited and Weekly Swiss entry schedules with bonus copy", () => {
    expect(describeEventEntry("open_free").maturityRequired).toBe(false);
    expect(describeEventEntry("new_player_phantom_draft").maturityRequired).toBe(
      false,
    );
    expect(describeEventEntry("collection_phantom_draft").entryLabel).toContain(
      "1,500",
    );
    expect(describeEventEntry("collection_keeper_draft").keepsCards).toBe(true);
    expect(describeEventEntry("collection_keeper_draft").sinkLabel).toBe(
      "+200 bonus / player",
    );
    expect(describeEventEntry("collection_keeper_sealed").sinkLabel).toBe(
      "+250 bonus / player",
    );
    expect(describeEventEntry("weekly_swiss_collection").sinkLabel).toBe(
      "+150 bonus / player",
    );
    expect(describeTrophyKind("weekly_swiss")).toBe("Weekly Swiss Winner");
  });
});
