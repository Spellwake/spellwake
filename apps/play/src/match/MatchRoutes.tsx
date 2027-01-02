import { useCallback, useEffect, useMemo, useRef, type ReactElement } from "react";
import { useSetAtom } from "jotai";
import { useQueryClient } from "@tanstack/react-query";
import {
  useLocation,
  useNavigate,
  useParams,
  useSearchParams,
} from "react-router-dom";
import type { SetRulesPlugin } from "@spellwake/application-contracts";
import { toast } from "@spellwake/ui";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import {
  friendlyErrorMessage,
  friendlyFailMessage,
} from "../lib/friendly-errors";
import { MatchLoadingScreen } from "../routes/match/MatchLoadingScreen";
import { MatchPage } from "../routes/match/MatchPage";
import { useConnectedMatch } from "./connected-match";
import { DeveloperScene, developerScene } from "./table-panels";
import { publicLineup, tableLineup } from "./table-lineup";
import { mobilePlatform, standalone, webHost } from "../pwa/runtime";
import { forgetTable, lastTable, rememberTable } from "../pwa/last-table";
import { keepTableAwake } from "./screen-wake";
import {
  rememberedPlaytestReturn,
  rememberPlaytestReturn,
  sanitizePlaytestReturnPath,
} from "./playtest-return";


export type PlaytestLaunchState = {
  customCardRevisionId?: string;
  cardName?: string;
  setPlugin?: SetRulesPlugin;
  returnPath?: string;
};

function ConnectedMatch(): ReactElement {
  const { state } = useAccount();
  const queryClient = useQueryClient();
  const accountId = state.status === "ready" ? state.session.accountId : null;
  const navigate = useNavigate();
  const { gameId } = useParams();
  const [params] = useSearchParams();
  const returnEventId = params.get("event");
  const linkedMatchId = params.get("match");
  const linkedReturnPath = sanitizePlaytestReturnPath(params.get("return"));
  const safeReturnPath = linkedReturnPath ?? rememberedPlaytestReturn(linkedMatchId);
  useEffect(() => {
    if (linkedMatchId && linkedReturnPath) rememberPlaytestReturn(linkedMatchId, linkedReturnPath);
  }, [linkedMatchId, linkedReturnPath]);
  const isOpenPlay = params.get("mode") === "open";
  const leave = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ["account-summary"] });
    void queryClient.invalidateQueries({ queryKey: ["economy-inventory"] });
    void navigate(
      safeReturnPath ??
        (returnEventId
          ? `/events/${encodeURIComponent(returnEventId)}/hub`
          : isOpenPlay
            ? "/open-play/tables"
            : "/collection/decks"),
    );
  }, [navigate, queryClient, safeReturnPath, returnEventId, isOpenPlay]);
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
  const scope = active ? source.developerScope : undefined;
  const scene = useMemo(() => developerScene(scope), [scope]);
  return <DeveloperScene.Provider value={scene}><MatchPage source={source} /></DeveloperScene.Provider>;
}

/** Immediate preparing-table view that launches a custom card playtest match in the background
 * with both player portraits visible on frame 1. */
export function PlaytestMatchRoute(): ReactElement {
  const { state, services } = useAccount();
  const navigate = useNavigate();
  const location = useLocation();
  const [params] = useSearchParams();
  const carryLineup = useSetAtom(tableLineup);
  const launchedRef = useRef<string | null>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const launchState = (location.state ?? null) as PlaytestLaunchState | null;
  const revisionId =
    launchState?.customCardRevisionId ?? params.get("revision") ?? "";
  const cardName =
    launchState?.cardName ?? params.get("name") ?? "Custom Card Playtest";
  const setPlugin = launchState?.setPlugin;
  const returnPath =
    sanitizePlaytestReturnPath(launchState?.returnPath ?? params.get("return")) ??
    "/open-play/custom-cards";

  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const accountId = owner?.accountId ?? null;

  const lineup = useMemo(() => {
    if (!accountId) return undefined;
    return publicLineup("Custom Card Playtest", accountId, [
      {
        id: "playtest-human",
        username: "You",
        aiTier: null,
        controllerKind: "human",
        seatIndex: 0,
        accountId,
      },
      {
        id: "playtest-bot",
        username: "Basic Bot",
        aiTier: "normal",
        controllerKind: "ai",
        seatIndex: 1,
        accountId: null,
      },
    ]);
  }, [accountId]);

  const leave = useCallback(() => {
    void navigate(returnPath, { replace: true });
  }, [navigate, returnPath]);

  useEffect(() => {
    if (!owner || !services || !lineup) return;
    if (!revisionId) {
      void navigate(returnPath, { replace: true });
      return;
    }
    const key = `${owner.accountId}:${revisionId}`;
    if (launchedRef.current === key) return;
    launchedRef.current = key;

    void (async () => {
      try {
        const token = await ownerBearer(services, owner);
        const input = {
          requestId: crypto.randomUUID(),
          customCardRevisionId: revisionId,
          ...(setPlugin ? { setPlugin } : {}),
        };
        const concedeOrphanedPlaytest = async (gameId: string, contextId: string) => {
          try {
            const freshToken = await ownerBearer(services, owner);
            const view = await services.api.gameView(freshToken, gameId, contextId);
            if (view.status === "success") {
              await services.api.gameCommand(freshToken, gameId, {
                requestId: crypto.randomUUID(),
                basis: view.data.basis,
                action: { kind: "concede" },
              });
            }
          } catch {
            // Best-effort cleanup if the user left while the playtest table was launching.
          }
        };
        let res = await services.api.playtestCustomCard(token, input);
        if (!mountedRef.current || launchedRef.current !== key) {
          if (res.status === "success") {
            void concedeOrphanedPlaytest(res.data.gameId, res.data.contextId);
          }
          return;
        }
        // The room may already be reserved when the bot grant or response is delayed.
        // Reopen the exact same receipt instead of creating a second room.
        if (res.status === "error" || (res.status === "fail" && res.data.bot)) {
          await new Promise(resolve => window.setTimeout(resolve, 1500));
          if (!mountedRef.current || launchedRef.current !== key) return;
          res = await services.api.playtestCustomCard(await ownerBearer(services, owner), input);
          if (!mountedRef.current || launchedRef.current !== key) {
            if (res.status === "success") {
              void concedeOrphanedPlaytest(res.data.gameId, res.data.contextId);
            }
            return;
          }
        }
        if (res.status === "success") {
          carryLineup({
            ...lineup,
            matchId: res.data.matchId,
            arriving: true,
          });
          void navigate(
            `/match/${res.data.gameId}?match=${res.data.matchId}&context=${res.data.contextId}&mode=open&return=${encodeURIComponent(returnPath)}`,
            { replace: true },
          );
          return;
        }
        let message = "Couldn’t start a test match right now.";
        if (res.status === "fail") {
          if (res.data.card === "not_playable") {
            message = "This card isn’t playable in the rules engine yet.";
          } else if (res.data.card === "layout_not_playtestable") {
            message = "This card layout can’t be playtested in a deck.";
          } else if (res.data.match) {
            message =
              "Finish or concede your active match before starting a card test.";
          } else if (res.data.bot) {
            message = res.data.bot;
          } else {
            message = friendlyFailMessage(res.data, message);
          }
        } else {
          message = friendlyErrorMessage(res.message, message);
        }
        toast.error(message);
        void navigate(returnPath, { replace: true });
      } catch (err) {
        if (!mountedRef.current) return;
        toast.error(
          friendlyErrorMessage(
            err instanceof Error ? err.message : null,
            "Couldn’t connect. Check your connection and try again.",
          ),
        );
        void navigate(returnPath, { replace: true });
      }
    })();
  }, [
    owner,
    services,
    lineup,
    revisionId,
    setPlugin,
    returnPath,
    carryLineup,
    navigate,
  ]);

  return (
    <MatchLoadingScreen
      {...(lineup ? { lineup } : {})}
      title="Custom Card Playtest"
      subtitle={cardName}
      structure="bo1"
      onLeave={leave}
    />
  );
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
