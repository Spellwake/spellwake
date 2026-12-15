import { useEffect, useState } from "react";
import { atom, useAtomValue, useSetAtom } from "jotai";
import type { TableOpening } from "@spellwake/application-contracts";
import { useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import type { MatchSource } from "./match-sources";
import { lobbyOpening } from "./opening-roll";
import type { TableParticipantPreview } from "../routes/events/tables-types";

export type LaunchSeat = Pick<
  TableParticipantPreview,
  "id" | "username" | "aiTier" | "controllerKind" | "seatIndex" | "accountId"
>;
export type LaunchLineup = {
  title: string;
  viewer: string;
  seats: LaunchSeat[];
};

// Carry only public identities across the route boundary, never decks or chat.
export function publicLineup(
  title: string,
  viewer: string,
  players: readonly LaunchSeat[],
): LaunchLineup {
  return {
    title,
    viewer,
    seats: players
      .map(
        ({ id, username, aiTier, controllerKind, seatIndex, accountId }) => ({
          id,
          username,
          aiTier,
          controllerKind,
          seatIndex,
          accountId,
        }),
      )
      .sort((a, b) => a.seatIndex - b.seatIndex),
  };
}

export const tableLineup = atom<
  | (LaunchLineup & {
      matchId: string;
      arriving: boolean;
      roll?: TableOpening | undefined;
    })
  | null
>(null);

export function useTableLineup(matchId?: string | null) {
  const [params] = useSearchParams();
  const { state } = useAccount();
  const current = useAtomValue(tableLineup);
  return current &&
    state.status === "ready" &&
    current.viewer === state.session.accountId &&
    current.matchId ===
      (matchId === undefined ? params.get("match") : matchId) &&
    (!current.roll ||
      !params.has("game") ||
      current.roll.gameId === params.get("game"))
    ? current
    : null;
}

/** Hold a reservation through admission, then pin the entrance decision for
 * this game. A delayed session refetch must never replace a playable table. */
export function useTableOpening(source: MatchSource) {
  const lineup = useTableLineup();
  const setLineup = useSetAtom(tableLineup);
  const [entry, setEntry] = useState<{
    matchId: string | null;
    gameId: string;
    opening: TableOpening | undefined;
    admitted: boolean;
  }>();
  const reserved = source.status === "opening" ? source : null;
  const game = source.status === "ready" ? source : null;
  const matchId =
    reserved?.matchId ?? game?.matchId ?? entry?.matchId ?? lineup?.matchId;
  const gameId =
    reserved?.opening.gameId ??
    game?.gameId ??
    entry?.gameId ??
    lineup?.roll?.gameId;
  const same =
    entry && entry.gameId === gameId && entry.matchId === matchId
      ? entry
      : null;
  const launch = lineup?.arriving && lineup.matchId === matchId ? lineup : null;
  const carried = launch?.roll?.gameId === gameId ? launch?.roll : undefined;
  const cached = same?.opening ?? carried;
  const opening =
    reserved?.opening ??
    (same?.admitted
      ? same.opening
      : game?.snapshot.turn
        ? undefined
        : game?.opening && (launch || same)
          ? launch
            ? lobbyOpening(game.opening, launch.seats)
            : game.opening
          : game && cached?.preparing ? undefined : cached);
  useEffect(() => {
    if (!gameId || !matchId || same?.admitted || (!game && !reserved)) return;
    if (
      game ||
      !same ||
      (same.opening?.preparing && reserved && !reserved.opening.preparing) ||
      (reserved?.opening.firstSeatId && !same.opening?.firstSeatId)
    ) {
      setEntry({
        matchId,
        gameId,
        admitted: !!game,
        opening: opening && { ...opening, yourChoice: false },
      });
    }
    if (game && launch) {
      setLineup((current) =>
        current === launch
          ? { ...launch, roll: undefined, arriving: false }
          : current,
      );
    }
  }, [game, reserved, matchId, gameId, same, opening, launch, setLineup]);
  // Once a game was admitted, a loading gap belongs to a different table
  // (e.g. waiting on the next reservation after sideboarding). Its old
  // scene no longer has a live child or an active roll to display.
  if (same?.admitted && !game && !reserved) return { opening: undefined, matchId };
  return { opening, matchId };
}
