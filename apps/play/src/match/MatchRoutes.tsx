import { useCallback, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { MatchPage } from "../routes/match/MatchPage";
import { useConnectedMatch } from "./connected-match";

function ConnectedMatch(): ReactElement {
  const navigate = useNavigate();
  const { gameId } = useParams();
  const [params] = useSearchParams();
  const leave = useCallback(
    () => void navigate("/collection/decks"),
    [navigate],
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
  return <ConnectedMatch />;
}
