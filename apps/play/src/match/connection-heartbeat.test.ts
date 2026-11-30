import { describe, expect, test } from "bun:test";
import {
  HEARTBEAT_STALE_MS,
  evaluateConnectionHeartbeat,
} from "./connection-heartbeat";

describe("connection-heartbeat", () => {
  test("reports live when synced within threshold and stale once silent freeze window elapses", () => {
    const base = 1_000_000;
    const healthy = evaluateConnectionHeartbeat("live", base, base + 4_000);
    expect(healthy).toEqual({
      status: "live",
      label: "Clock synced",
      isWarning: false,
    });

    const stale = evaluateConnectionHeartbeat(
      "live",
      base,
      base + HEARTBEAT_STALE_MS + 3_000,
    );
    expect(stale).toEqual({
      status: "stale",
      label: "Sync delayed (18s)",
      isWarning: true,
    });
  });

  test("preserves connecting, reconnecting, and ended transport states", () => {
    expect(evaluateConnectionHeartbeat("reconnecting", 0, 100).isWarning).toBe(
      true,
    );
    expect(evaluateConnectionHeartbeat("connecting", 0, 100).status).toBe(
      "connecting",
    );
    expect(evaluateConnectionHeartbeat("ended", 0, 100).status).toBe("ended");
  });
});
