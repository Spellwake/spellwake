import { atom, useAtomValue } from "jotai";
import type { TableOpening } from "@spellwake/application-contracts";
import { useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import type { TableParticipantPreview } from "../routes/events/tables-types";

export type LaunchSeat = Pick<TableParticipantPreview,
  "id" | "username" | "aiTier" | "controllerKind" | "seatIndex" | "accountId">;
export type LaunchLineup = {
  title: string;
  viewer: string;
  seats: LaunchSeat[];
};

// Carry only public identities across the route boundary, never decks or chat.
export function publicLineup(title: string, viewer: string, players: readonly LaunchSeat[]): LaunchLineup {
  return {
    title,
    viewer,
    seats: players.map(({ id, username, aiTier, controllerKind, seatIndex, accountId }) =>
      ({ id, username, aiTier, controllerKind, seatIndex, accountId }))
      .sort((a, b) => a.seatIndex - b.seatIndex),
  };
}

export const tableLineup = atom<(LaunchLineup & {
  matchId: string;
  roll?: TableOpening | undefined;
}) | null>(null);

export function useTableLineup(matchId?: string | null) {
  const [params] = useSearchParams();
  const { state } = useAccount();
  const current = useAtomValue(tableLineup);
  return current && state.status === "ready" && current.viewer === state.session.accountId &&
    current.matchId === (matchId === undefined ? params.get("match") : matchId) &&
    (!current.roll || !params.has("game") || current.roll.gameId === params.get("game")) ? current : null;
}
