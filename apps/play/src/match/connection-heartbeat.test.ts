import { describe, expect, test } from "bun:test";
import {
  canReopenStream,
  streamWatchdog,
  HEARTBEAT_STALE_MS,
  evaluateConnectionHeartbeat,
} from "./connection-heartbeat";

describe("connection-heartbeat", () => {
  test("a concurrent Keep can invalidate the initial stream without ending the connection", () => {
    expect(canReopenStream({ basis: "stale" })).toBe(true);
    expect(canReopenStream({ cursor: "unavailable" })).toBe(true);
    expect(canReopenStream({ account: "unavailable" })).toBe(false);
    expect(canReopenStream({ game: "unavailable" })).toBe(false);
    expect(canReopenStream({ session: "unauthorized", basis: "stale" })).toBe(false);
  });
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

test("a silent stream expires once and cleanup cancels expiry", async () => {
  let calls = 0;
  const read = streamWatchdog(() => calls++, 10);
  read.reset();
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(calls).toBe(1);
  read.reset();
  read.stop();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(calls).toBe(1);
});
