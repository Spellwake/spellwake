import { lazy, Suspense, useCallback, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import { MatchPage } from "../routes/match/MatchPage";
import { useConnectedMatch } from "./connected-match";

/**
 * DEMO_DATA_MUST_DELETE: DEV-only lazy import for the 3D tabletop game engine
 * harness. Completely omitted from production builds (`import.meta.env.DEV` is
 * statically replaced with `false` by Vite).
 */
const DevDemoMatch = import.meta.env.DEV
  ? lazy(async () => ({
      default: (await import("./DevDemoMatch_MUST_DELETE")).DevDemoMatch,
    }))
  : null;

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

/**
 * Live match route. Production builds always use `ConnectedMatch`.
 * Local DEV builds without an API fall back to `DevDemoMatch` (DEMO_DATA_MUST_DELETE)
 * for 3D tabletop engine iteration only.
 */
export function MatchRoute(): ReactElement {
  const { state } = useAccount();
  if (import.meta.env.DEV && DevDemoMatch && state.status === "unconfigured") {
    return (
      <Suspense fallback={null}>
        <DevDemoMatch />
      </Suspense>
    );
  }
  return <ConnectedMatch />;
}
