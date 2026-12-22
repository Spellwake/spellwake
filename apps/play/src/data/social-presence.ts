import { useEffect, useRef } from "react";
import type { PresenceStatus } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "./account";

/** Heartbeat cadence (server considers presence stale after 90s). */
export const PRESENCE_HEARTBEAT_MS = 55_000;
/** Inactivity threshold before transitioning from online to away. */
export const PRESENCE_IDLE_AWAY_MS = 5 * 60 * 1000;

export function deriveLocalPresenceStatus({
  isHidden,
  lastActivityAt,
  now,
  idleMs = PRESENCE_IDLE_AWAY_MS,
}: {
  isHidden: boolean;
  lastActivityAt: number;
  now: number;
  idleMs?: number;
}): Extract<PresenceStatus, "online" | "away"> {
  if (isHidden) return "away";
  if (now - lastActivityAt >= idleMs) return "away";
  return "online";
}

/**
 * Maintains automatic online / away / offline presence for the signed-in account.
 * Sends a lightweight heartbeat while active, flips to away when the tab hides or
 * idles for 5 minutes, and clears presence on unmount or pagehide.
 */
export function usePresenceHeartbeat(enabled = true): void {
  const { state, services } = useAccount();
  const owner =
    enabled && state.status === "ready" && state.session.state === "active"
      ? state.session
      : null;
  const lastActivityRef = useRef<number>(Date.now());
  const lastSentStatusRef = useRef<PresenceStatus | null>(null);
  const cachedBearerRef = useRef<string | null>(null);

  useEffect(() => {
    if (!owner || !services) {
      lastSentStatusRef.current = null;
      cachedBearerRef.current = null;
      return;
    }

    let disposed = false;
    let inFlight: AbortController | null = null;
    lastActivityRef.current = Date.now();

    const currentStatus = (): Extract<PresenceStatus, "online" | "away"> =>
      deriveLocalPresenceStatus({
        isHidden:
          typeof document !== "undefined" &&
          document.visibilityState === "hidden",
        lastActivityAt: lastActivityRef.current,
        now: Date.now(),
      });

    const send = async (status: PresenceStatus) => {
      if (disposed) return;
      inFlight?.abort();
      const controller = new AbortController();
      inFlight = controller;
      try {
        const bearer = await ownerBearer(services, owner);
        if (disposed || !bearer) return;
        cachedBearerRef.current = bearer;
        lastSentStatusRef.current = status;
        await services.api.reportPresence(
          bearer,
          owner.accountId,
          status,
          controller.signal,
        );
      } catch {
        // Presence is best-effort; never interrupt gameplay or surface toasts.
      }
    };

    const sendOfflineKeepalive = () => {
      const bearer = cachedBearerRef.current;
      if (!bearer) return;
      lastSentStatusRef.current = "offline";
      try {
        void fetch(`${services.api.origin}/v1/social/presence`, {
          method: "POST",
          headers: {
            Authorization: `Bearer ${bearer}`,
            "Content-Type": "application/json",
          },
          body: JSON.stringify({ status: "offline" }),
          keepalive: true,
          cache: "no-store",
        });
      } catch {
        // Ignore teardown transport errors.
      }
    };

    const syncIfChanged = () => {
      const next = currentStatus();
      if (next !== lastSentStatusRef.current) {
        void send(next);
      }
    };

    const handleActivity = () => {
      lastActivityRef.current = Date.now();
      if (lastSentStatusRef.current === "away") {
        syncIfChanged();
      }
    };

    const handleVisibilityOrFocus = () => {
      if (
        typeof document !== "undefined" &&
        document.visibilityState === "visible"
      ) {
        lastActivityRef.current = Date.now();
      }
      syncIfChanged();
    };

    // Immediate initial heartbeat on sign-in / app open.
    void send(currentStatus());

    const timer = window.setInterval(() => {
      if (
        typeof document !== "undefined" &&
        document.visibilityState === "hidden"
      ) {
        return;
      }
      void send(currentStatus());
    }, PRESENCE_HEARTBEAT_MS);

    const activityEvents = [
      "pointerdown",
      "keydown",
      "touchstart",
      "wheel",
    ] as const;
    for (const eventName of activityEvents) {
      window.addEventListener(eventName, handleActivity, { passive: true });
    }
    document.addEventListener("visibilitychange", handleVisibilityOrFocus);
    window.addEventListener("focus", handleVisibilityOrFocus);
    window.addEventListener("pagehide", sendOfflineKeepalive);

    return () => {
      disposed = true;
      inFlight?.abort();
      window.clearInterval(timer);
      for (const eventName of activityEvents) {
        window.removeEventListener(eventName, handleActivity);
      }
      document.removeEventListener("visibilitychange", handleVisibilityOrFocus);
      window.removeEventListener("focus", handleVisibilityOrFocus);
      window.removeEventListener("pagehide", sendOfflineKeepalive);
      sendOfflineKeepalive();
    };
  }, [owner, services]);
}
