import { useCallback, useEffect, type ReactElement } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import { MatchPage } from "../routes/match/MatchPage";
import { useConnectedMatch } from "./connected-match";
import { mobilePlatform, standalone, webHost } from "../pwa/runtime";
import { forgetTable, lastTable, rememberTable } from "../pwa/last-table";
import { keepTableAwake } from "./screen-wake";

function ConnectedMatch(): ReactElement {
  const { state } = useAccount();
  const queryClient = useQueryClient();
  const accountId = state.status === "ready" ? state.session.accountId : null;
  const navigate = useNavigate();
  const { gameId } = useParams();
  const [params] = useSearchParams();
  const returnEventId = params.get("event");
  const isOpenPlay = params.get("mode") === "open";
  const leave = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ["account-summary"] });
    void queryClient.invalidateQueries({ queryKey: ["economy-inventory"] });
    void navigate(
      returnEventId
        ? `/events/${encodeURIComponent(returnEventId)}/hub`
        : isOpenPlay
          ? "/open-play/tables"
          : "/collection/decks",
    );
  }, [navigate, queryClient, returnEventId, isOpenPlay]);
  const source = useConnectedMatch(
    {
      gameId: gameId ?? params.get("game"),
      contextId: params.get("context"),
      matchId: params.get("match"),
      roomId: params.get("room"),
    },
    leave,
  );
  const active = source.status === "ready" && !source.result && source.connectionState === "live";
  const matchId = source.status === "ready" ? source.matchId : null;
  const finished = source.status === "ready" && !!source.result;
  useEffect(() => {
    if (!finished) return;
    void queryClient.invalidateQueries({ queryKey: ["account-summary"] });
    void queryClient.invalidateQueries({ queryKey: ["economy-inventory"] });
  }, [finished, queryClient]);
  useEffect(() => {
    if (!webHost || !standalone() || !accountId || !matchId) return;
    if (active) rememberTable(accountId, matchId);
    else if (finished && lastTable(accountId) === matchId) forgetTable();
  }, [accountId, matchId, active, finished]);
  useEffect(() => {
    if (active && webHost && (mobilePlatform() || standalone()) && navigator.wakeLock) {
      return keepTableAwake(navigator.wakeLock, document);
    }
    return undefined;
  }, [active]);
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
