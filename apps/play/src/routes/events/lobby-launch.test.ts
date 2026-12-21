import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { ActiveSessionResponse } from "@spellwake/application-contracts";
import { awaitingStarter, followLaunch, releaseFailedVote } from "./lobby-launch";

const preparing = { status: "success", data: { state: "running", preparing: true } } as const;
const opened = { status: "success", data: { state: "running", matchId: "match" } } as const;
const lost = { status: "error", message: "Unavailable" } as const;
const running: ActiveSessionResponse = {
  activeSyncEvent: {
    eventId: "table", state: "running", title: "Commander", playMode: "open",
    cardSource: "constructed", tournamentStructure: "single_match", currentRound: 1,
    totalRounds: 1, isHost: true, hostIsSpectator: false, participantId: "seat", seatIndex: 0,
  },
  activeMatch: null,
};
const choosing: ActiveSessionResponse = {
  ...running,
  activeSyncEvent: { ...running.activeSyncEvent!, awaitingStarter: true },
};
const active: ActiveSessionResponse = {
  ...running,
  activeMatch: {
    matchId: "match", state: "active", eventId: "table", eventPairingId: null,
    mode: "open", structure: "bo1",
  },
};

beforeEach(() => { jest.useFakeTimers(); });
afterEach(() => { jest.useRealTimers(); });

async function elapse(ms: number) {
  for (let elapsed = 0; elapsed < ms; elapsed += 250) {
    // Drain the read, timeout race and subsequent state transition.
    for (let step = 0; step < 8; step++) await Promise.resolve();
    jest.advanceTimersByTime(250);
  }
}

test("bot preparation can outlast the old 9s loop without spamming start", async () => {
  const begin = Date.now();
  let calls = 0;
  const launch = followLaunch(preparing, {
    eventId: "table", signal: new AbortController().signal, session: async () => running,
    start: async () => {
      calls++;
      return Date.now() - begin >= 12_000 ? opened : preparing;
    },
  });
  await elapse(20_000);
  expect(await launch).toEqual(opened);
  expect(calls).toBeLessThanOrEqual(7);
});

test("a long human choice spends no bot budget and does not replay start", async () => {
  let session = choosing;
  const launch = followLaunch(preparing, {
    eventId: "table", signal: new AbortController().signal, session: async () => session,
    start: async () => { throw new Error("Must wait for the chooser"); },
  });
  await elapse(119_000);
  session = active;
  await elapse(1_000);
  expect(await launch).toEqual(opened);
});

test("a confirmed choice can resume a reservation even after losing the acknowledgment", async () => {
  let session = choosing;
  let calls = 0;
  const launch = followLaunch(lost, {
    eventId: "table", signal: new AbortController().signal, session: async () => session,
    start: async () => { calls++; return opened; },
  });
  await elapse(5_000);
  session = running;
  await elapse(5_000);
  expect(await launch).toEqual(opened);
  expect(calls).toBe(1);
});

test("an ambiguous network failure only recovers the matching live game", async () => {
  const launch = {
    eventId: "table", signal: new AbortController().signal, session: async () => active,
    start: async () => { throw new Error("Never post blindly"); },
  };
  expect(await followLaunch(lost, launch)).toEqual(opened);
  expect(await followLaunch(lost, { ...launch, eventId: "other" })).toEqual(lost);
  const unreachable = followLaunch(lost, { ...launch, session: async () => null });
  await elapse(2_000);
  expect(await unreachable).toEqual(lost);
  const refusal = { status: "fail", data: { event: "Rejected" } } as const;
  expect(await followLaunch(refusal, { ...launch, eventId: "other" })).toEqual(refusal);
  expect(await followLaunch(refusal, { ...launch, session: async () => running })).toEqual(refusal);
});

test("a conflicting host start observes a concurrent admission without another POST", async () => {
  const refusal = { status: "fail", data: { event: "Rejected" } } as const;
  const reserved = { ...active, activeMatch: { ...active.activeMatch!, state: "ready" } };
  let reads = 0;
  const launch = {
    eventId: "table", signal: new AbortController().signal,
    session: async () => ++reads === 1 ? reserved : active,
    start: async () => { throw new Error("Never repeat a rejected start"); },
  };
  const admission = followLaunch(refusal, launch);
  await elapse(1_000);
  expect(await admission).toEqual(opened);
  expect(reads).toBe(2);
  expect(await followLaunch(refusal, launch)).toEqual(opened);
  const rejected = followLaunch(refusal, { ...launch, session: async () => reserved });
  await elapse(2_000);
  expect(await rejected).toEqual(refusal);
});

test("fresh selection is visible after failed reads, but never for a different event", async () => {
  const options = {
    eventId: "table", signal: new AbortController().signal,
    session: async () => null, start: async () => opened,
  };
  const failure = followLaunch(preparing, options).catch((error: unknown) => error);
  await elapse(2_000);
  expect(await failure).toEqual(new Error("Table status unavailable"));
  expect(awaitingStarter(choosing, "table")).toBe(true);
  expect(awaitingStarter(choosing, "other")).toBe(false);
  expect(await followLaunch(lost, { ...options, session: async () => active })).toEqual(opened);
});

test("leaving cancels preparation and a stalled service has a bounded wait", async () => {
  const controller = new AbortController();
  const options = {
    eventId: "table", signal: controller.signal, session: async () => running,
    start: async () => preparing,
  };
  const cancelled = followLaunch(preparing, options);
  controller.abort();
  expect(await cancelled).toBeNull();
  const stalled = followLaunch(preparing, { ...options, signal: new AbortController().signal });
  await elapse(48_000);
  expect((await stalled)?.status).toBe("fail");
});

test("a paused session read cannot block the launch indefinitely", async () => {
  const launch = followLaunch(preparing, {
    eventId: "table", signal: new AbortController().signal,
    session: () => new Promise(() => {}),
    start: async () => { throw new Error("No session confirmation"); },
  });
  const outcome = launch.catch((error: unknown) => error);
  await elapse(18_000);
  expect(await outcome).toEqual(new Error("Table status unavailable"));
});

test("a slow committed start can finish after timeout without retrying or dropping its chooser", async () => {
  let session: ActiveSessionResponse | null = null;
  const launch = followLaunch(lost, {
    eventId: "table", signal: new AbortController().signal,
    session: async () => session,
    start: async () => { throw new Error("First request is still opening the table"); },
  });
  await elapse(500);
  session = running;
  await elapse(2_000);
  session = choosing;
  await elapse(8_000);
  session = active;
  await elapse(1_000);
  expect(await launch).toEqual(opened);
});

test("alternating choice and setup cannot extend the absolute deadline", async () => {
  let reads = 0;
  const launch = followLaunch(preparing, {
    eventId: "table", signal: new AbortController().signal,
    session: async () => ++reads % 2 ? choosing : running,
    start: async () => preparing,
  });
  await elapse(171_000);
  expect((await launch)?.status).toBe("fail");
});

test("pre-commit constructed preparing response resumes start while lobby stays in lobby state", async () => {
  const preCommit = { status: "success", data: { state: "preparing", preparing: true } } as const;
  const lobby: ActiveSessionResponse = {
    activeSyncEvent: { ...running.activeSyncEvent!, state: "lobby" },
    activeMatch: null,
  };
  let calls = 0;
  const launch = followLaunch(preCommit, {
    eventId: "table",
    signal: new AbortController().signal,
    session: async () => (calls === 0 ? lobby : running),
    start: async () => {
      calls++;
      return opened;
    },
  });
  await elapse(2_000);
  expect(await launch).toEqual(opened);
  expect(calls).toBe(1);
});

test("failed launches release only the original lobby countdown", () => {
  const deadline = "2026-12-21T19:04:05Z";
  const lobby = { state: "lobby", countdownEndsAt: deadline };
  expect(releaseFailedVote(deadline, lobby)).toBe(true);
  expect(releaseFailedVote(deadline, { ...lobby, state: "running" })).toBe(false);
  expect(releaseFailedVote(deadline, { ...lobby, countdownEndsAt: "2026-12-21T19:04:11Z" })).toBe(false);
  expect(releaseFailedVote(deadline, null)).toBe(false);
  expect(releaseFailedVote(null, { state: "lobby", countdownEndsAt: null })).toBe(false);
});
