import { atom, useAtomValue } from "jotai";
import { useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import type { SearchDeck } from "../routes/collection/SearchFrame";
import type { LobbyDeckOption } from "../routes/events/TableLobbyView";
import type { SeatBadgeDisplay } from "./match-sources";

// Only the local player's presentation crosses the navigation. Keep it in
// memory, separate from the public lineup and the shared load reports.
export const tableIntro = atom<
  | ({
      accountId: string;
      deck: SearchDeck | null;
    } & (
      | {
          mode: "ranked";
          roomId: string;
          length: string | null;
          badge: SeatBadgeDisplay;
        }
      | { mode: "hosted"; matchId: string }
    ))
  | null
>(null);

export function lobbyDeck(
  deck: LobbyDeckOption | undefined,
): SearchDeck | null {
  if (!deck) return null;
  return {
    name: deck.name,
    format: deck.formatName,
    appearance: deck.appearance ?? {
      colors: [],
      faceArt: deck.showcaseArtUrl ?? null,
    },
  };
}

export function useTableIntro() {
  const [params] = useSearchParams();
  const { state } = useAccount();
  const intro = useAtomValue(tableIntro);
  if (
    !intro ||
    state.status !== "ready" ||
    intro.accountId !== state.session.accountId
  )
    return null;
  const matches =
    intro.mode === "ranked"
      ? params.get("room") === intro.roomId
      : params.get("match") === intro.matchId;
  return matches ? intro : null;
}
