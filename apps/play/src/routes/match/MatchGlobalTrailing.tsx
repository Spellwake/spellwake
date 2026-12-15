import type { ReactElement } from "react";
import { GlobalUtilityCluster } from "../../components/shell/GlobalUtilityCluster";

/** Live games, replays and spectator views supply their own Leave table action. */
export function MatchGlobalTrailing({
  onLeaveTable,
}: {
  onLeaveTable: () => void;
}): ReactElement {
  return <GlobalUtilityCluster onLeaveTable={onLeaveTable} />;
}
