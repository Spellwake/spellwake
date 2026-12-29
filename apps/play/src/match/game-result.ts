import type { z } from "zod";
import {
  gameSummarySchema,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { GameResult } from "./match-sources";
import { isEmperor } from "./seat-counters";

/** A game as its match records it. */
export type GameRow = z.infer<typeof gameSummarySchema>;

/** The one game's row among a match's games, where it reads as the contract says. */
export function gameRow(
  items: readonly unknown[],
  gameId: string,
): GameRow | null {
  for (const item of items) {
    const row = gameSummarySchema.safeParse(item);
    if (row.success && row.data.id === gameId) return row.data;
  }
  return null;
}

/** Only Giant teams lose together on any concession. An Emperor's generals
 * and members of open teams can leave while their teammates keep playing. */
export function concessionPrompt(snapshot: PlayerSnapshot) {
  const viewer = snapshot.players.find((player) => player.seatId === snapshot.viewerSeatId);
  if (viewer?.kingdomsRole === "king") {
    return {
      title: "Concede as King?",
      description: "Your concession ends the game for everyone.",
    };
  }
  if (viewer?.sharedTeamLife || (viewer && isEmperor(viewer))) {
    return {
      title: "Concede for your team?",
      description: "Your entire team will lose this game.",
    };
  }
  if (viewer?.teamId !== undefined) {
    const teammate = snapshot.players.some((player) =>
      player.teamId === viewer.teamId && player.seatId !== viewer.seatId && !player.eliminated,
    );
    return {
      title: "Concede game?",
      description: teammate
        ? "You’ll leave the game. Your team can keep playing."
        : "You’re the last player on your team. Your team will lose this game.",
    };
  }
  return {
    title: "Concede match?",
    description: snapshot.players.length > 2
      ? "You’ll leave the active turn order immediately and can stay to watch."
      : "This ends the match immediately and awards the game to your opponent.",
  };
}

function sharesLife(player: PlayerSnapshot["players"][number], snapshot: PlayerSnapshot) {
  return player.sharedTeamLife ||
    (snapshot.archenemy?.sharedLife && snapshot.archenemy.seatId !== player.seatId);
}

/**
 * Why the game ended, in the table's words. The game records a cause, not a
 * sentence, and only says what it knows: a loss is explained only where the
 * table itself shows why.
 */
function reasonFor(
  outcome: GameResult["outcome"],
  cause: string | null,
  snapshot: PlayerSnapshot,
): string | null {
  if (outcome === "no-result") return "The game could not be finished.";
  if (outcome === "draw") return null;
  const twoSeats = snapshot.players.length === 2;
  if (cause === "native_turn_timeout") {
    if (!twoSeats) return "The game ended when a player ran out of time.";
    return outcome === "lost"
      ? "You ran out of time to act."
      : "Your opponent ran out of time to act.";
  }
  const isTeamGame = snapshot.players.some((player) => player.teamId !== undefined);
  if (outcome === "won") {
    if (cause === "native_won_by_effect") return "A card won you the game.";
    const role = snapshot.players.find(
      (player) => player.seatId === snapshot.viewerSeatId,
    )?.kingdomsRole;
    if (role === "bandit") return "The King fell. Both Bandits win.";
    if (role === "king" || role === "knight") return "The King and Knight defeated their enemies.";
    if (role === "assassin") return "You are the last survivor.";
    if (isTeamGame) {
      const viewer = snapshot.players.find(
        (player) => player.seatId === snapshot.viewerSeatId,
      );
      const opposingTeam = snapshot.players.filter(
        (player) => player.teamId !== viewer?.teamId,
      );
      if (cause === "native_concession") {
        if (opposingTeam.some(isEmperor)) return "The opposing Emperor conceded.";
        return viewer?.sharedTeamLife ? "The opposing team conceded." : "An opponent conceded.";
      }
      if (
        cause === "native_checked_losses" &&
        opposingTeam.length > 0 &&
        opposingTeam.every((player) => sharesLife(player, snapshot) && Number(player.life) <= 0)
      ) {
        return "The opposing team’s life reached 0.";
      }
      return "Opposing team defeated.";
    }
    if (!twoSeats) return "Every other player is out.";
    return cause === "native_concession"
      ? "Your opponent conceded."
      : "Your opponent is out.";
  }
  if (cause === "native_won_by_effect") return "A card won the game.";
  if (cause === "native_response_timeout") return "Response timed out.";
  const viewer = snapshot.players.find(
    (player) => player.seatId === snapshot.viewerSeatId,
  );
  return cause === "native_checked_losses" && viewer && Number(viewer.life) <= 0
    ? sharesLife(viewer, snapshot)
      ? "Your team’s life reached 0."
      : "Your life reached 0."
    : null;
}

/**
 * How a game came out for the viewer, from its row in the match's games.
 * Null while the game is still being played.
 */
export function gameResult(
  row: GameRow,
  snapshot: PlayerSnapshot,
): GameResult | null {
  if (row.state === "reserved" || row.state === "active") return null;
  const recorded = row.result;
  if (
    row.state !== "completed" ||
    !recorded ||
    recorded.outcome === "no_contest"
  )
    return {
      outcome: "no-result",
      reason: reasonFor("no-result", null, snapshot),
      winnerSeatIds: [],
    };
  if (recorded.outcome === "draw")
    return { outcome: "draw", reason: null, winnerSeatIds: [] };
  // A Kingdoms winner may already have left, and other roles may still be private.
  // Only the recorded seats establish the winning side.
  if (recorded.winnerSeatIds === null && snapshot.players.some(player => player.kingdomsRole)) {
    return {
      outcome: "no-result",
      reason: "The game ended, but the winning side is unavailable.",
      winnerSeatIds: [],
    };
  }
  const winnerSeatIds = recorded.winnerSeatIds ?? remainingWinners(snapshot);
  const outcome = winnerSeatIds.includes(snapshot.viewerSeatId)
    ? "won"
    : "lost";
  return {
    outcome,
    reason: reasonFor(outcome, recorded.endReason, snapshot),
    winnerSeatIds,
  };
}

// Older records can omit the winners. A general who left the table still
// shares a win with their Emperor when only that team remains.
function remainingWinners(snapshot: PlayerSnapshot): string[] {
  const live = snapshot.players.filter((player) => !player.eliminated);
  const team = live[0]?.teamId;
  const side = team !== undefined && live.every((player) => player.teamId === team)
    ? snapshot.players.filter((player) => player.teamId === team)
    : live;
  return side.map((player) => player.seatId);
}

/**
 * Whether the table itself looks finished: at most one side is still in. The
 * result is asked for sooner then; it is never assumed from this.
 */
export function looksFinished(snapshot: PlayerSnapshot): boolean {
  const live = snapshot.players.filter((player) => !player.eliminated);
  return new Set(live.map((player) => player.teamId ?? player.seatId)).size <= 1;
}
