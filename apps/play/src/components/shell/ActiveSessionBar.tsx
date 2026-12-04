import type { ReactElement } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { ActionButton } from "@spellwake/ui";
import { Play } from "@spellwake/ui/icons";
import type { ActiveSyncEventSummary } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import * as s from "../../routes/events/event-surfaces.css";

function routeForEvent(ev: ActiveSyncEventSummary): string {
  switch (ev.state) {
    case "lobby":
      return `/events/${ev.eventId}`;
    case "drafting":
      return `/events/${ev.eventId}/draft`;
    case "deckbuilding":
      return `/events/${ev.eventId}/deckbuild`;
    case "running":
      return `/events/${ev.eventId}/hub`;
  }
}

function phaseLabel(ev: ActiveSyncEventSummary): string {
  switch (ev.state) {
    case "lobby":
      return "Lobby Open";
    case "drafting":
      return "Drafting";
    case "deckbuilding":
      return "Deckbuilding";
    case "running":
      return `Round ${Math.max(1, ev.currentRound)} of ${ev.totalRounds}`;
  }
}

/**
 * Quiet boot-time resume bar backed by `GET /v1/me/active-session`.
 * Hidden when unauthenticated, in preview mode, when no active session exists,
 * or when the user is already on the target event/match route.
 */
export function ActiveSessionBar(): ReactElement | null {
  const { state: accountState, services } = useAccount();
  const location = useLocation();
  const navigate = useNavigate();

  const isDemoPreview =
    import.meta.env.DEV &&
    new URLSearchParams(location.search).get("preview") === "demo";

  const owner =
    !isDemoPreview &&
    accountState.status === "ready" &&
    accountState.session.accountId
      ? { ...accountState.session, accountId: accountState.session.accountId }
      : null;

  const sessionQuery = useQuery({
    queryKey: ["my-active-session", owner?.accountId],
    enabled: !!owner && !!services,
    staleTime: 15_000,
    refetchOnWindowFocus: true,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.readMyActiveSession(
        await ownerBearer(services, owner),
        signal,
      );
      return res.status === "success" ? res.data : null;
    },
  });

  if (!owner || !sessionQuery.data) return null;

  const { activeMatch, activeSyncEvent } = sessionQuery.data;

  if (activeMatch) {
    const targetPath = `/match/${activeMatch.matchId}`;
    if (location.pathname.startsWith("/match")) return null;
    return (
      <div className={s.resumeBar} role="status" aria-label="Active match resume">
        <div className={s.resumeLeft}>
          <span className={s.bronzeBadge} data-tone="ready">
            Match In Progress
          </span>
          <span>You have an active {activeMatch.structure.toUpperCase()} match.</span>
        </div>
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          icon={<Play />}
          onClick={() => void navigate(targetPath)}
        >
          Resume Match
        </ActionButton>
      </div>
    );
  }

  if (activeSyncEvent) {
    const targetPath = routeForEvent(activeSyncEvent);
    if (location.pathname === targetPath) return null;
    return (
      <div className={s.resumeBar} role="status" aria-label="Active event resume">
        <div className={s.resumeLeft}>
          <span className={s.bronzeBadge} data-tone="warn">
            {phaseLabel(activeSyncEvent)}
          </span>
          <span>{activeSyncEvent.title}</span>
        </div>
        <ActionButton
          treatment="compact-form"
          emphasis="primary"
          icon={<Play />}
          onClick={() => void navigate(targetPath)}
        >
          Resume Event
        </ActionButton>
      </div>
    );
  }

  return null;
}
