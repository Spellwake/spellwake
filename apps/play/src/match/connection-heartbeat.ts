import type { MatchConnectionState } from "./match-sources";

/** Only a revision race or an expired stream cursor permits a fresh read.
 * Never turn account, game, or authorization failures into retries. */
export function canReopenStream(failure: Record<string, string>) {
  return Object.keys(failure).length === 1 &&
    (failure.basis === "stale" || failure.cursor === "unavailable");
}

/**
 * Threshold in milliseconds after which a live match without any server snapshot
 * or heartbeat update surfaces a visible sync-delay warning so a silent client
 * freeze never masquerades as opponent slow-play.
 */
export const HEARTBEAT_STALE_MS = 15_000;

export type HeartbeatStatus =
  | "live"
  | "stale"
  | "connecting"
  | "reconnecting"
  | "ended";

export type HeartbeatSummary = {
  status: HeartbeatStatus;
  label: string;
  /** True when the player should be alerted immediately (stale or reconnecting). */
  isWarning: boolean;
};

/**
 * Evaluate visible connection health from the transport state and the timestamp
 * of the latest server-confirmed snapshot or heartbeat.
 */
export function evaluateConnectionHeartbeat(
  connectionState: MatchConnectionState,
  lastServerSyncAtMs: number,
  nowMs: number,
  staleThresholdMs: number = HEARTBEAT_STALE_MS,
): HeartbeatSummary {
  if (connectionState === "ended") {
    return { status: "ended", label: "Disconnected", isWarning: false };
  }
  if (connectionState === "reconnecting") {
    return { status: "reconnecting", label: "Reconnecting…", isWarning: true };
  }
  if (connectionState === "connecting") {
    return { status: "connecting", label: "Connecting…", isWarning: false };
  }

  const ageMs = Math.max(0, nowMs - lastServerSyncAtMs);
  if (ageMs >= staleThresholdMs) {
    const seconds = Math.floor(ageMs / 1000);
    return {
      status: "stale",
      label: `Sync delayed (${seconds}s)`,
      isWarning: true,
    };
  }
  return {
    status: "live",
    label: "Clock synced",
    isWarning: false,
  };
}

/** A successful stream sends a keepalive every five seconds. Drop only the
 * stalled read after three misses. Recovery resumes from the last seen cursor. */
export function streamWatchdog(
  expired: () => void,
  timeout = HEARTBEAT_STALE_MS,
  page?: Document,
) {
  let timer: ReturnType<typeof setTimeout>;
  let last = Date.now();
  let stopped = false;
  // A suspended browser can pause timers for minutes. Compare wall time as
  // soon as play resumes so a stale stream goes through normal cursor recovery.
  const resume = () => {
    if (page?.visibilityState === "visible" && Date.now() - last >= timeout) expire();
  };
  const stop = () => {
    stopped = true;
    clearTimeout(timer);
    page?.removeEventListener("visibilitychange", resume);
    page?.defaultView?.removeEventListener("pageshow", resume);
    page?.defaultView?.removeEventListener("online", resume);
    page?.defaultView?.removeEventListener("offline", expire);
  };
  const expire = () => {
    if (stopped) return;
    stop();
    expired();
  };
  const reset = () => {
    if (stopped) return;
    last = Date.now();
    clearTimeout(timer);
    timer = setTimeout(expire, timeout);
  };
  page?.addEventListener("visibilitychange", resume);
  page?.defaultView?.addEventListener("pageshow", resume);
  page?.defaultView?.addEventListener("online", resume);
  page?.defaultView?.addEventListener("offline", expire);
  reset();
  return { reset, stop };
}

/** A new connection can arrive during backoff, e.g. Wi-Fi handing off to cellular.
 * The caller only resumes the read loop, never a command. */
export function waitToReconnect(signal: AbortSignal, delay: number, network: EventTarget) {
  return new Promise<void>((resolve) => {
    if (signal.aborted) return resolve();
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      network.removeEventListener("online", done);
      resolve();
    };
    const timer = setTimeout(done, delay);
    network.addEventListener("online", done);
    signal.addEventListener("abort", done);
  });
}
