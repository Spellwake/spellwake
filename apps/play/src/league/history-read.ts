import type { z } from "zod";
import {
  matchSeatSchema,
  matchSummarySchema,
  type MatchDetail,
} from "@spellwake/application-contracts";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  resolvePortraitSealId,
} from "@spellwake/rank-emblem/spec";
import type { GameRow } from "../match/game-result";
import type {
  HistoryMatch,
  HistoryOpponent,
  HistoryRating,
} from "./history-sources";

export type MatchSummary = z.infer<typeof matchSummarySchema>;
type MatchSeat = z.infer<typeof matchSeatSchema>;

/** The seats of a match that read as the contract says, in seat order. */
export function seatRows(items: readonly unknown[]): MatchSeat[] {
  return items
    .flatMap((item) => {
      const seat = matchSeatSchema.safeParse(item);
      return seat.success ? [seat.data] : [];
    })
    .sort((a, b) => Number(a.seatIndex) - Number(b.seatIndex));
}

/**
 * The finished matches of those read, newest first. The server lists matches
 * in the order of their ids, which is not the order they were played.
 */
export function finishedNewestFirst(
  matches: readonly MatchSummary[],
): MatchSummary[] {
  return matches
    .filter(
      (match) => match.state === "completed" || match.state === "no_contest",
    )
    .sort((a, b) => Date.parse(b.startedAt) - Date.parse(a.startedAt));
}

/** Games won by the viewer and by the other seat, where each game names its winner. */
function gamesWon(
  games: readonly GameRow[],
  ownSeatId: string,
): { you: number; them: number } {
  const won = (mine: boolean) =>
    games.filter(
      (game) =>
        game.result?.outcome === "win" &&
        game.result.winnerSeatIds !== null &&
        game.result.winnerSeatIds.includes(ownSeatId) === mine,
    ).length;
  return { you: won(true), them: won(false) };
}

function parseRatingChange(
  raw: MatchDetail["ownRating"],
): HistoryRating | null {
  if (!raw) return null;
  const before = Number(raw.before);
  const delta = Number(raw.delta);
  const after = Number(raw.after);
  if (!Number.isFinite(before) || !Number.isFinite(delta) || !Number.isFinite(after)) {
    return null;
  }
  return { before, delta, after };
}

function seatOpponent(seat: MatchSeat, competitive: boolean): HistoryOpponent {
  if (seat.controllerKind !== "human" || !seat.person) {
    return {
      playerId: null,
      username: "Spellwake Bot",
      isDeleted: false,
      sealId: DEFAULT_UNBADGED_SEAL_ID,
    };
  }
  const sealId = resolvePortraitSealId({
    context: competitive ? "competitive" : "casual",
    selectedBadge: seat.selectedBadge ?? null,
    activePatreonTier:
      seat.supporterTier ?? (seat.supporter ? "initiate" : null),
    highestRank: seat.highestRank ?? null,
    formatRank: seat.formatRank ?? null,
  });
  return {
    playerId: seat.person.isDeleted ? null : seat.person.id,
    username: seat.person.username,
    isDeleted: seat.person.isDeleted,
    sealId,
  };
}

/** One finished match as its row shows it. */
export function historyMatch(
  detail: MatchDetail,
  seats: readonly MatchSeat[],
  games: readonly GameRow[],
  formatName: string,
): HistoryMatch {
  const { match, ownSeatId, result } = detail;
  const others = seats.filter((seat) => seat.id !== ownSeatId);
  const tally = gamesWon(games, ownSeatId);
  let outcome: HistoryMatch["outcome"] = "no-result";
  if (result?.outcome === "draw") outcome = "draw";
  else if (result?.outcome === "win") {
    if (result.winnerSeatIds)
      outcome = result.winnerSeatIds.includes(ownSeatId) ? "won" : "lost";
    // An older record may not name its winner; its games still do.
    else if (tally.you !== tally.them)
      outcome = tally.you > tally.them ? "won" : "lost";
  }
  const game1 = games[0] as
    | (GameRow & {
        startingSeatId?: string | null;
        firstSeatId?: string | null;
      })
    | undefined;
  const starterId = game1?.startingSeatId ?? game1?.firstSeatId ?? null;
  const wentFirst =
    typeof starterId === "string" && starterId.length > 0
      ? starterId === ownSeatId
      : null;

  let durationSec: number | null = null;
  if (result?.committedAt) {
    const startMs = Date.parse(match.startedAt);
    const endMs = Date.parse(result.committedAt);
    if (Number.isFinite(startMs) && Number.isFinite(endMs) && endMs >= startMs) {
      durationSec = Math.round((endMs - startMs) / 1000);
    }
  }

  const opponentDetails = others.map((seat) =>
    seatOpponent(seat, match.competitive),
  );
  const deckName = detail.ownDeckName?.trim() || null;
  const rating = parseRatingChange(detail.ownRating);

  return {
    matchId: match.id,
    outcome,
    opponents: opponentDetails.map((o) => o.username),
    opponentDetails,
    formatId: match.formatId,
    formatName: match.customFormatName ?? formatName,
    ranked: match.competitive,
    games: match.structure === "bo3" && others.length === 1 ? tally : null,
    startedAt: match.startedAt,
    durationSec,
    deckName,
    rating,
    ...(wentFirst !== null ? { wentFirst } : {}),
  };
}
