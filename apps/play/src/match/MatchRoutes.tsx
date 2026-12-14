import { useCallback, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import { MatchPage } from "../routes/match/MatchPage";
import { useConnectedMatch } from "./connected-match";

function ConnectedMatch(): ReactElement {
  const navigate = useNavigate();
  const { gameId } = useParams();
  const [params] = useSearchParams();
  const returnEventId = params.get("event");
  const leave = useCallback(
    () =>
      void navigate(
        returnEventId
          ? `/events/${encodeURIComponent(returnEventId)}/hub`
          : "/collection/decks",
      ),
    [navigate, returnEventId],
  );
  const source = useConnectedMatch(
    {
      gameId: gameId ?? params.get("game"),
      contextId: params.get("context"),
      matchId: params.get("match"),
      roomId: params.get("room"),
    },
    leave,
  );
  return <MatchPage source={source} />;
}

/** Live match route backed by the connected application service. */
export function MatchRoute(): ReactElement {
  const { state } = useAccount();
  const { gameId } = useParams();
  const [params] = useSearchParams();
  // Never carry a snapshot, opening or stream cursor across accounts or tables.
  const key = JSON.stringify([
    state.status === "ready" ? state.session.accountId : null,
    params.get("match"), gameId ?? params.get("game"), params.get("context"), params.get("room"),
  ]);
  return <ConnectedMatch key={key} />;
}
