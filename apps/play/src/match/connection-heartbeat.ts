import type { MatchConnectionState } from "./match-sources";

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
    return { status: "ended", label: "Ended", isWarning: false };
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
