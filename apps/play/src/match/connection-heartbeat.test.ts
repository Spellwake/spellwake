import { describe, expect, spyOn, test } from "bun:test";
import {
  canReopenStream,
  streamWatchdog,
  waitToReconnect,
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

test("a phone going offline drops its stale read immediately, only once", () => {
  const network = new EventTarget();
  let drops = 0;
  const page = Object.assign(new EventTarget(), { visibilityState: "visible", defaultView: network });
  const read = streamWatchdog(() => drops++, HEARTBEAT_STALE_MS, page as Document);
  network.dispatchEvent(new Event("offline"));
  expect(drops).toBe(1);
  network.dispatchEvent(new Event("offline"));
  network.dispatchEvent(new Event("online"));
  read.stop();
  expect(drops).toBe(1);
});

test("the read loop wakes during backoff on a new connection or a route change", async () => {
  const network = new EventTarget();
  const controller = new AbortController();
  const online = waitToReconnect(controller.signal, 60_000, network);
  network.dispatchEvent(new Event("online"));
  await online;
  const leaving = waitToReconnect(controller.signal, 60_000, network);
  controller.abort();
  await leaving;
  await waitToReconnect(controller.signal, 60_000, network);
});

test("returning to a suspended table expires only a stale stream, once", () => {
  const clock = spyOn(Date, "now").mockReturnValue(1000);
  const page = Object.assign(new EventTarget(), {
    visibilityState: "visible",
    defaultView: new EventTarget(),
  });
  let calls = 0;
  const read = streamWatchdog(() => calls++, HEARTBEAT_STALE_MS, page as Document);
  try {
    clock.mockReturnValue(8000);
    read.reset();
    clock.mockReturnValue(19000);
    page.defaultView.dispatchEvent(new Event("pageshow"));
    expect(calls).toBe(0);
    page.visibilityState = "hidden";
    clock.mockReturnValue(30000);
    page.defaultView.dispatchEvent(new Event("online"));
    expect(calls).toBe(0);
    page.visibilityState = "visible";
    page.dispatchEvent(new Event("visibilitychange"));
    page.defaultView.dispatchEvent(new Event("online"));
    expect(calls).toBe(1);
  } finally {
    clock.mockRestore();
    read.stop();
  }
});
