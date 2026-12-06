import type { HistoryMatch } from "./history-sources";

/** Transparent personal ledger summary computed strictly from finished matches. */
export type FairPlayHistorySummary = {
  totalMatches: number;
  wins: number;
  losses: number;
  draws: number;
  winRatePct: number | null;
  wentFirstCount: number;
  wentSecondCount: number;
  playFirstPct: number | null;
  /** Active consecutive W or L streak from the most recent decided match. */
  currentStreak: { outcome: "won" | "lost"; count: number } | null;
  /** Longest consecutive win streak across the supplied matches. */
  bestWinStreak: number;
};

/** Compute win rate, streaks, and Play/Draw percentages across newest-first matches. */
export function summarizeMatchHistory(
  matches: readonly HistoryMatch[],
): FairPlayHistorySummary {
  let wins = 0;
  let losses = 0;
  let draws = 0;
  let wentFirstCount = 0;
  let wentSecondCount = 0;

  let currentStreak: { outcome: "won" | "lost"; count: number } | null = null;
  let streakClosed = false;
  let runningWinStreak = 0;
  let bestWinStreak = 0;

  for (const match of matches) {
    if (match.outcome === "won") {
      wins += 1;
      runningWinStreak += 1;
      if (runningWinStreak > bestWinStreak) bestWinStreak = runningWinStreak;
    } else if (match.outcome === "lost") {
      losses += 1;
      runningWinStreak = 0;
    } else if (match.outcome === "draw") {
      draws += 1;
      runningWinStreak = 0;
    }

    if (!streakClosed) {
      if (match.outcome === "won" || match.outcome === "lost") {
        if (!currentStreak) {
          currentStreak = { outcome: match.outcome, count: 1 };
        } else if (currentStreak.outcome === match.outcome) {
          currentStreak = {
            outcome: currentStreak.outcome,
            count: currentStreak.count + 1,
          };
        } else {
          streakClosed = true;
        }
      } else if (match.outcome === "draw") {
        streakClosed = true;
      }
    }

    if (match.wentFirst === true) wentFirstCount += 1;
    else if (match.wentFirst === false) wentSecondCount += 1;
  }

  const decided = wins + losses;
  const playDrawTracked = wentFirstCount + wentSecondCount;

  return {
    totalMatches: matches.length,
    wins,
    losses,
    draws,
    winRatePct: decided > 0 ? Math.round((wins / decided) * 1000) / 10 : null,
    wentFirstCount,
    wentSecondCount,
    playFirstPct:
      playDrawTracked > 0
        ? Math.round((wentFirstCount / playDrawTracked) * 1000) / 10
        : null,
    currentStreak,
    bestWinStreak,
  };
}

function escapeCsvField(value: string): string {
  if (/[",\r\n]/.test(value)) {
    return `"${value.replace(/"/g, '""')}"`;
  }
  return value;
}

/** Format finished matches as RFC-4180 CSV for independent player stat tracking. */
export function formatMatchHistoryCsv(
  matches: readonly HistoryMatch[],
): string {
  const header = [
    "match_id",
    "started_at",
    "format",
    "ranked",
    "deck_name",
    "duration_sec",
    "outcome",
    "rating_before",
    "rating_delta",
    "rating_after",
    "went_first",
    "games_you",
    "games_them",
    "opponents",
  ].join(",");

  const rows = matches.map((match) => {
    const wentFirstCell =
      match.wentFirst === true
        ? "play"
        : match.wentFirst === false
          ? "draw"
          : "";
    return [
      escapeCsvField(match.matchId),
      escapeCsvField(match.startedAt),
      escapeCsvField(match.formatName),
      match.ranked ? "true" : "false",
      escapeCsvField(match.deckName ?? ""),
      match.durationSec != null ? String(match.durationSec) : "",
      escapeCsvField(match.outcome),
      match.rating ? String(match.rating.before) : "",
      match.rating ? String(match.rating.delta) : "",
      match.rating ? String(match.rating.after) : "",
      wentFirstCell,
      match.games ? String(match.games.you) : "",
      match.games ? String(match.games.them) : "",
      escapeCsvField(match.opponents.join("; ")),
    ].join(",");
  });

  return [header, ...rows].join("\n");
}

/** Format finished matches plus summary metrics as pretty-printed JSON. */
export function formatMatchHistoryJson(
  matches: readonly HistoryMatch[],
  exportedAtIso: string = new Date().toISOString(),
): string {
  return JSON.stringify(
    {
      schema: "spellwake.match-history.v1",
      exportedAt: exportedAtIso,
      summary: summarizeMatchHistory(matches),
      matches,
    },
    null,
    2,
  );
}
