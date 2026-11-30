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
};

/** Compute lifetime win rate and Play/Draw percentages across finished matches. */
export function summarizeMatchHistory(
  matches: readonly HistoryMatch[],
): FairPlayHistorySummary {
  let wins = 0;
  let losses = 0;
  let draws = 0;
  let wentFirstCount = 0;
  let wentSecondCount = 0;

  for (const match of matches) {
    if (match.outcome === "won") wins += 1;
    else if (match.outcome === "lost") losses += 1;
    else if (match.outcome === "draw") draws += 1;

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
    "outcome",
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
      match.matchId,
      match.startedAt,
      match.formatName,
      match.ranked ? "true" : "false",
      match.outcome,
      wentFirstCell,
      match.games ? String(match.games.you) : "",
      match.games ? String(match.games.them) : "",
      match.opponents.join("; "),
    ]
      .map(escapeCsvField)
      .join(",");
  });

  return [header, ...rows].join("\n");
}

/** Format finished matches plus computed Play/Draw summary as structured JSON. */
export function formatMatchHistoryJson(
  matches: readonly HistoryMatch[],
  exportedAtIso: string = new Date().toISOString(),
): string {
  return JSON.stringify(
    {
      exportedAt: exportedAtIso,
      summary: summarizeMatchHistory(matches),
      matches,
    },
    null,
    2,
  );
}
