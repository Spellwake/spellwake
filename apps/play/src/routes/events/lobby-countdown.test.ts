import { expect, test } from "bun:test";
import { blocksReadiness, countdownResponse, eventPollMs, lobbyRefreshMs, startAfterCountdown } from "./lobby-countdown";

test("a failed poll slows down, terminal events stop and recovery restores normal cadence", () => {
  const first = { status: "error", errorUpdateCount: 1, dataUpdatedAt: 0, errorUpdatedAt: 1000 };
  expect(eventPollMs(first)).toBeGreaterThanOrEqual(5000);
  expect(eventPollMs({ ...first, errorUpdateCount: 10 })).toBeGreaterThanOrEqual(15000);
  expect(eventPollMs({ ...first, dataUpdatedAt: 900, errorUpdateCount: 10 })).toBeLessThan(7000);
  expect(eventPollMs({ ...first, status: "success" })).toBe(3000);
  expect(eventPollMs({ ...first, status: "success" }, 1500)).toBe(1500);
  expect(eventPollMs(first, false)).toBe(false);
});

test("ready seats and spectator hosts watch for the first countdown tick", () => {
  const event = { state: "lobby", origin: "player" };
  const seats = [{ account_id: "host", is_ready: true }];
  expect(lobbyRefreshMs(event, seats, "host")).toBe(1500);
  expect(lobbyRefreshMs(event, [{ is_self: true, is_ready: true }], "guest")).toBe(1500);
  expect(lobbyRefreshMs(event, seats, "unready")).toBe(3000);
  expect(lobbyRefreshMs({
    ...event, host_is_spectator: true, host_account_id: "watch",
  }, [], "watch")).toBe(1500);
  expect(lobbyRefreshMs({ ...event, origin: "system_scheduled" }, seats, "host")).toBe(3000);
  expect(lobbyRefreshMs({ ...event, state: "completed" }, seats, "host")).toBe(false);
});

test("waiting on a seat or reversing a vote never locks personal readiness", () => {
  for (const key of [null, "ready", "bot", "bot-tier:2", "lend", "kick:3"]) {
    expect(blocksReadiness(key)).toBe(false);
  }
  for (const key of ["deck", "start", "cancel", "leave"]) {
    expect(blocksReadiness(key)).toBe(true);
  }
});

const deadline = "2026-12-12T18:00:05.123456+00:00";

test("only an early start on the same countdown can resume", () => {
  const early = { countdownEndsAt: deadline, remainingMs: "240" };
  expect(countdownResponse(early, deadline)).toBe(240);
  expect(countdownResponse(early, "2026-12-12T18:00:10Z")).toBe(0);
  expect(countdownResponse(early, null)).toBe(0);
  expect(countdownResponse({ countdownCancelled: "Waiting" }, deadline)).toBe(0);
});

test("real refusals and invalid clock data never retry", () => {
  for (const remainingMs of ["-1", "0", "0.5", "5001", "bad"]) {
    expect(countdownResponse({ countdownEndsAt: deadline, remainingMs }, deadline)).toBeNull();
  }
  expect(countdownResponse({ ready: "Choose a legal deck." }, deadline)).toBeNull();
});

const early = { status: "fail", data: { countdownEndsAt: deadline, remainingMs: "1" } } as const;
const stopped = { status: "fail", data: { countdownCancelled: "Waiting" } } as const;
const opened = { status: "success", data: { state: "running" } } as const;

test("a Stop between the roster read and launch returns to the lobby", async () => {
  let requests = 0;
  let refreshes = 0;
  const result = await startAfterCountdown(
    deadline,
    async () => (++requests === 1 ? early : stopped),
    async () => (++refreshes === 1 ? deadline : null),
    new AbortController().signal,
  );
  expect(result).toBeNull();
  expect([requests, refreshes]).toEqual([2, 2]);
});

test("a replacement deadline cannot inherit the previous start", async () => {
  let requests = 0;
  const result = await startAfterCountdown(
    deadline,
    async () => (++requests === 1 ? early : opened),
    async () => "2026-12-12T18:00:10Z",
    new AbortController().signal,
  );
  expect(result).toBeNull();
  expect(requests).toBe(1);
});

test("the same clock can finish once, even with clock skew", async () => {
  let requests = 0;
  const result = await startAfterCountdown(
    deadline,
    async () => (++requests === 1 ? early : opened),
    async () => deadline,
    new AbortController().signal,
  );
  expect(result).toEqual(opened);
  expect(requests).toBe(2);
});
