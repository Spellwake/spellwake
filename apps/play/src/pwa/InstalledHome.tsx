import { useEffect, useState } from "react";
import { Navigate, useLocation } from "react-router-dom";
import { useAccount } from "../auth/AccountProvider";
import { EmblemLoader } from "../components/shell/EmblemLoader";
import { useActiveSession } from "../data/active-session";
import { matchPath } from "../routes/events/event-paths";
import { canResumeTable, forgetTable, lastTable } from "./last-table";

/** Only the installed app's first, bare / navigation is eligible. Invitations,
 * shortcuts, account entry and manual navigation retain their destinations. */
export function InstalledHome() {
  const location = useLocation();
  const { state } = useAccount();
  const accountId = state.status === "ready" ? state.session.accountId : null;
  const [launch] = useState(() => {
    if (!accountId || location.key !== "default" || location.search || location.hash) return null;
    return { accountId, matchId: lastTable(accountId) };
  });
  const saved = launch && launch.accountId === accountId ? launch.matchId : null;
  const session = useActiveSession(!!saved, true);
  const verified = session.isFetchedAfterMount && session.isSuccess ? session.data : null;
  const match = verified?.activeMatch;
  useEffect(() => {
    if (accountId && saved && verified && match?.matchId !== saved && lastTable(accountId) === saved) {
      forgetTable();
    }
  }, [accountId, saved, verified, match]);

  if (saved && session.isFetching) return <EmblemLoader label="Checking your table" tone="brand" />;
  if (match && canResumeTable(saved, match)) {
    return <Navigate replace to={matchPath(match.matchId, false, null, null, match.eventId)} />;
  }
  return <Navigate replace to="/collection/decks" />;
}
