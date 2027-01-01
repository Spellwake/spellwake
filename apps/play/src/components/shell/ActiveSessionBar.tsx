import { useState, type ReactElement } from "react";
import { useLocation, useNavigate } from "react-router-dom";
import { ActionButton, ConfirmationDialog, Dialog, toast } from "@spellwake/ui";
import { LogOut, Play } from "@spellwake/ui/icons";
import type { ActiveSyncEventSummary } from "@spellwake/application-contracts";
import { rejoinState } from "../../match/rejoin-state";
import { useActiveSession } from "../../data/active-session";
import { activeEventPath, matchPath } from "../../routes/events/event-paths";
import * as s from "../../routes/events/event-surfaces.css";
import * as u from "../utility-dialog.css";
import * as activeStyles from "./active-session.css";

function phaseLabel(ev: ActiveSyncEventSummary): string {
  switch (ev.state) {
    case "lobby":
      return "Lobby Open";
    case "drafting":
      return "Drafting";
    case "deckbuilding":
      return "Deckbuilding";
    case "running":
      if (ev.tournamentStructure === "single_match") return "Table";
      return `Round ${Math.max(1, ev.currentRound)} of ${ev.totalRounds}`;
  }
}

export type ActiveSessionBarProps = {
  /** Ends this device's session. Null where there is no account to leave. */
  signOut?: (() => Promise<boolean>) | null;
};

/**
 * Active-session recovery backed by `GET /v1/me/active-session`.
 * - An active match opens a non-dismissible modal offering only Rejoin match
 *   or Sign out, avoiding any inline banner that shifts the main layout.
 * - Locked-in event phases (`drafting`, `deckbuilding`, `running`) open a
 *   rejoin prompt; pre-start `lobby` stays a resume bar so players can edit
 *   decks while waiting for seats to fill.
 */
export function ActiveSessionBar({
  signOut = null,
}: ActiveSessionBarProps): ReactElement | null {
  const location = useLocation();
  const navigate = useNavigate();
  const [dismissedKey, setDismissedKey] = useState<string | null>(null);
  const [isSigningOut, setIsSigningOut] = useState(false);

  const isOnMatchRoute = location.pathname.startsWith("/match");
  const sessionQuery = useActiveSession(!isOnMatchRoute);
  if (!sessionQuery.data) return null;

  const { activeMatch, activeSyncEvent } = sessionQuery.data;

  function handleSignOut(): void {
    if (!signOut || isSigningOut) return;
    setIsSigningOut(true);
    void signOut()
      .then((isSignedOut) => {
        if (isSignedOut) {
          void navigate("/sign-in", { replace: true });
        } else {
          setIsSigningOut(false);
          toast.error("Couldn’t sign out.", { id: "sign-out-failed" });
        }
      })
      .catch(() => {
        setIsSigningOut(false);
        toast.error("Couldn’t sign out.", { id: "sign-out-failed" });
      });
  }

  const unavailableDismissKey =
    activeMatch ? `spellwake:unavailable-match:${activeMatch.matchId}` : null;
  if (activeMatch) {
    if (isOnMatchRoute) return null;
    let marker = null;
    try {
      if (unavailableDismissKey) marker = window.sessionStorage.getItem(unavailableDismissKey);
    } catch {
      // Storage can be blocked. Keep normal rejoin available in that case.
    }
    const recovery = rejoinState(activeMatch, marker);
    if (recovery === "superseded") return null;
    const matchMarkedUnavailable = recovery === "dismissible";
    if (matchMarkedUnavailable && dismissedKey === unavailableDismissKey) return null;
    const tournamentId =
      activeSyncEvent?.eventId === activeMatch.eventId &&
      activeSyncEvent.tournamentStructure !== "single_match"
        ? activeSyncEvent.eventId
        : null;
    const targetPath = matchPath(
      activeMatch.matchId,
      false,
      null,
      null,
      tournamentId,
    );
    if (location.pathname === targetPath) return null;
    const modeLabel = activeMatch.mode === "open" ? "Open Play" : "Collection";

    return (
      <Dialog
        open
        size="compact"
        dismissible={false}
        className={u.shell}
        title="Rejoin active match"
        titleBadge={
          <span className={u.titleEyebrow}>
            {`${activeMatch.structure.toUpperCase()} · ${modeLabel}`}
          </span>
        }
        actions={
          <>
            <ActionButton
              treatment="form"
              emphasis="primary"
              icon={<Play />}
              className={activeStyles.rejoinAction}
              disabled={isSigningOut}
              onClick={() => {
                try {
                  if (unavailableDismissKey) window.sessionStorage.removeItem(unavailableDismissKey);
                } catch {
                  // Storage is optional.
                }
                void navigate(targetPath);
              }}
            >
              Rejoin match
            </ActionButton>
            {signOut && (
              <ActionButton
                treatment="form"
                icon={<LogOut />}
                className={activeStyles.leaveAction}
                pending={isSigningOut}
                onClick={handleSignOut}
              >
                Sign out
              </ActionButton>
            )}
            {matchMarkedUnavailable && (
              <ActionButton
                treatment="form"
                className={activeStyles.leaveAction}
                disabled={isSigningOut}
                onClick={() => {
                  if (unavailableDismissKey) setDismissedKey(unavailableDismissKey);
                }}
              >
                Dismiss
              </ActionButton>
            )}
          </>
        }
      >
        <p className={u.lead}>Your match is still in progress.</p>
      </Dialog>
    );
  }

  if (activeSyncEvent) {
    const targetPath = activeEventPath(activeSyncEvent);
    const isTable =
      activeSyncEvent.tournamentStructure === "single_match" &&
      (activeSyncEvent.state === "running" || activeSyncEvent.state === "lobby");
    const rejoinLabel = isTable ? "Rejoin Table" : "Rejoin Event";
    const eventPrefix = `/events/${activeSyncEvent.eventId}`;
    if (
      location.pathname === targetPath ||
      location.pathname.startsWith(`${eventPrefix}/`)
    ) {
      return null;
    }
    const isLockedInPhase = activeSyncEvent.state !== "lobby";
    const key = `event:${activeSyncEvent.eventId}:${activeSyncEvent.state}`;
    const showModal = isLockedInPhase && dismissedKey !== key;

    return (
      <>
        {isLockedInPhase && (
          <ConfirmationDialog
            open={showModal}
            appearance="lobby"
            title={`Rejoin ${activeSyncEvent.title}?`}
            description={
              isTable
                ? "Return to your table."
                : `Your event is currently in ${phaseLabel(activeSyncEvent)}. Return to your table so you don't miss picks or round check-in.`
            }
            confirmLabel={rejoinLabel}
            cancelLabel="Stay here"
            onConfirm={() => void navigate(targetPath)}
            onCancel={() => setDismissedKey(key)}
          />
        )}
        {(!isLockedInPhase || !showModal) && (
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
              {rejoinLabel}
            </ActionButton>
          </div>
        )}
      </>
    );
  }

  return null;
}
