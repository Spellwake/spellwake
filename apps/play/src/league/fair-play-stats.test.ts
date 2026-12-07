import { describe, expect, test } from "bun:test";
import type { HistoryMatch } from "./history-sources";
import {
  formatMatchHistoryCsv,
  formatMatchHistoryJson,
  summarizeMatchHistory,
} from "./fair-play-stats";

describe("fair-play-stats", () => {
  const sample: HistoryMatch[] = [
    {
      matchId: "m-1",
      outcome: "won",
      opponents: ["Alice"],
      formatName: "Standard",
      ranked: true,
      games: { you: 2, them: 1 },
      startedAt: "2026-11-29T12:00:00Z",
      durationSec: 840,
      deckName: "Azorius Control",
      rating: { before: 1824, delta: 18, after: 1842 },
      wentFirst: true,
    },
    {
      matchId: "m-2",
      outcome: "lost",
      opponents: ["Bob, Jr.", "Cara"],
      formatName: "Commander",
      ranked: false,
      games: null,
      startedAt: "2026-11-29T11:00:00Z",
      wentFirst: false,
    },
    {
      matchId: "m-3",
      outcome: "won",
      opponents: ["Dan"],
      formatName: "Modern",
      ranked: true,
      games: { you: 2, them: 0 },
      startedAt: "2026-11-29T10:00:00Z",
      wentFirst: true,
    },
  ];

  test("summarizes win rate, streaks, and play/draw percentages cleanly", () => {
    expect(summarizeMatchHistory(sample)).toEqual({
      totalMatches: 3,
      wins: 2,
      losses: 1,
      draws: 0,
      winRatePct: 66.7,
      wentFirstCount: 2,
      wentSecondCount: 1,
      playFirstPct: 66.7,
      currentStreak: { outcome: "won", count: 1 },
      bestWinStreak: 1,
    });
  });

  test("exports RFC-4180 escaped CSV and structured JSON", () => {
    const csv = formatMatchHistoryCsv(sample);
    const lines = csv.split("\n");
    expect(lines).toHaveLength(4);
    expect(lines[0]).toBe(
      "match_id,started_at,format,ranked,deck_name,duration_sec,outcome,rating_before,rating_delta,rating_after,went_first,games_you,games_them,opponents",
    );
    expect(lines[1]).toBe(
      "m-1,2026-11-29T12:00:00Z,Standard,true,Azorius Control,840,won,1824,18,1842,play,2,1,Alice",
    );
    expect(lines[2]).toContain('"Bob, Jr.; Cara"');

    const parsed = JSON.parse(
      formatMatchHistoryJson(sample, "2026-11-29T15:00:00Z"),
    ) as {
      exportedAt: string;
      summary: { playFirstPct: number };
      matches: HistoryMatch[];
    };
    expect(parsed.exportedAt).toBe("2026-11-29T15:00:00Z");
    expect(parsed.summary.playFirstPct).toBe(66.7);
    expect(parsed.matches).toHaveLength(3);
  });
});
