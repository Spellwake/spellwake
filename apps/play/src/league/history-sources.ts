import type { PortraitSealId } from "@spellwake/rank-emblem/spec";
import type { SourceGap } from "../decks/deck-sources";

/** Opponent seat identity used to render portrait seals and open profiles. */
export type HistoryOpponent = {
  playerId: string | null;
  username: string;
  isDeleted: boolean;
  sealId: PortraitSealId;
};

/** Ranked rating transition recorded for the viewer in a finished match. */
export type HistoryRating = {
  before: number;
  delta: number;
  after: number;
};

/** One finished match, as the player who played it sees it. */
export type HistoryMatch = {
  matchId: string;
  outcome: "won" | "lost" | "draw" | "no-result";
  /** Everyone else at the table, in seat order. */
  opponents: readonly string[];
  /** Rich opponent seat identities for portraits and profile dialogs. */
  opponentDetails?: readonly HistoryOpponent[];
  formatId?: string;
  formatName: string;
  ranked: boolean;
  /** Games won by each side in a match of several; null for a single game. */
  games: { you: number; them: number } | null;
  /** When the match started, as an instant. */
  startedAt: string;
  /** Total elapsed match duration in seconds, when committedAt is known. */
  durationSec?: number | null;
  /** The viewer's own deck name from their seat's deck revision, when known. */
  deckName?: string | null;
  /** Viewer's ranked rating change for this match, when rated. */
  rating?: HistoryRating | null;
  /** Whether the viewer went first in Game 1, when known. */
  wentFirst?: boolean | null;
};

/** A match in the list; its facts are null while they are still being read. */
export type HistoryEntry = { matchId: string; match: HistoryMatch | null };

export type HistoryFormatOption = {
  id: string;
  name: string;
};

export type HistorySeasonOption = {
  id: string;
  label: string;
  startAt: string;
  endAt: string;
  active: boolean;
};

export type HistorySource =
  | { status: SourceGap }
  | {
      status: "ready";
      /** Newest first. */
      entries: readonly HistoryEntry[];
      /** Known formats for the left filter rail (falls back to formats seen in entries). */
      formats?: readonly HistoryFormatOption[];
      /** Known league seasons for the top Season dropdown filter. */
      seasons?: readonly HistorySeasonOption[];
      hasMore: boolean;
      /** Shows the next older matches. */
      loadMore: () => void;
      /** Set when the list could not be read; it leaves by itself. */
      notice: string | null;
      dismissNotice: () => void;
    };

export const OUTCOME_LABEL: Record<HistoryMatch["outcome"], string> = {
  won: "Won",
  lost: "Lost",
  draw: "Draw",
  "no-result": "No result",
};

/** "Alex", "Alex and Morgan", "Alex and 4 others". */
export function opponentsLine(opponents: readonly string[]): string {
  const [first, second] = opponents;
  if (!first) return "No opponent";
  if (opponents.length === 1) return first;
  if (opponents.length === 2) return `${first} and ${second}`;
  return `${first} and ${opponents.length - 1} others`;
}

/** Compact match duration ("14m", "1h 4m", "<1m", or "—"). */
export function durationLine(durationSec: number | null | undefined): string {
  if (durationSec == null || !Number.isFinite(durationSec) || durationSec < 0) {
    return "—";
  }
  const totalMinutes = Math.round(durationSec / 60);
  if (totalMinutes < 1) return "<1m";
  if (totalMinutes < 60) return `${totalMinutes}m`;
  const hours = Math.floor(totalMinutes / 60);
  const mins = totalMinutes % 60;
  return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
}

/** "Today", "Yesterday", or the day and month; the year once it is not this one. */
export function playedLine(startedAt: string, now: Date): string {
  const played = new Date(startedAt);
  const day = (date: Date) =>
    new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const days = Math.round((day(now) - day(played)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  return played.toLocaleDateString(undefined, {
    day: "numeric",
    month: "short",
    ...(played.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}
