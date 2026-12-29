import { expect, test } from "bun:test";
import {
  playerReconnectSchema,
  type PlayerCursor,
  type PlayerSnapshot,
} from "@spellwake/application-contracts";
import { ApplicationApi } from "../data/application-api";
import {
  COMMAND_SYNC_SSE_GRACE_MS,
  checkConnectedView,
  recoverConnectedMatch,
  syncAcceptedCommandView,
  type AwaitingViewHandle,
} from "./connected-match-recovery";
import { previewSnapshot } from "./preview-table";

const table = previewSnapshot(6);
const { gameId, contextId } = table.basis;
const other = table.players[1]!.seatId;
function board(
  revision: string,
  viewerSeatId = table.viewerSeatId,
): PlayerSnapshot {
  return {
    ...table,
    viewerSeatId,
    basis: { ...table.basis, revision },
    throughEventSequence: revision,
  };
}
function cursorOf({
  basis,
  viewerSeatId,
  throughEventSequence,
}: PlayerSnapshot): PlayerCursor {
  return {
    basis,
    viewerSeatId,
    throughEventSequence,
    token: `cursor-${basis.revision}`,
  };
}
const current = board("9");
const previous = cursorOf(current);
const next = board("10");
const foreign = board("10", other);
const success = (snapshot: PlayerSnapshot, cursor = cursorOf(snapshot)) => ({
  status: "success",
  data: playerReconnectSchema.parse({ snapshot, cursor, receipts: [] }),
});

function connection(reply: unknown, fallback: PlayerSnapshot) {
  const controller = new AbortController();
  const calls: { path: string; body: unknown }[] = [];
  const published: { snapshot: PlayerSnapshot; cursor: PlayerCursor | null }[] =
    [];
  const api = ApplicationApi.create(
    "https://api.example",
    async (input, init) => {
      const path = new URL(String(input)).pathname;
      calls.push({ path, body: JSON.parse(String(init?.body)) });
      return Response.json(
        path.endsWith("/view")
          ? { status: "success", data: { snapshot: fallback } }
          : reply,
      );
    },
  )!;
  const options = {
    api,
    bearer: "owner",
    signal: controller.signal,
    target: { gameId, contextId },
    current: () => current,
    cursor: previous,
    publish: (snapshot: PlayerSnapshot, cursor: PlayerCursor | null) => {
      published.push({ snapshot, cursor });
    },
  };
  return { options, calls, published, controller };
}

const resume = {
  path: `/v1/games/${gameId}/reconnect`,
  body: { receipts: { gameId, contextId, outstanding: [] }, cursor: previous },
};
const read = { path: `/v1/games/${gameId}/view`, body: { gameId, contextId } };

test("revision 9 stays locked on a stale 8/7 reply or a different seat until a current player read", async () => {
  const stale = success(board("8"), cursorOf(board("7")));
  for (const [reply, fallback] of [
    [stale, foreign],
    [success(foreign), board("8")],
    [success(board("8")), foreign],
  ] as const) {
    const { options, calls, published } = connection(reply, fallback);
    expect(await recoverConnectedMatch(options)).toBe("retry");
    expect(published).toEqual([]);
    expect(calls).toEqual([resume, read]);
  }
  const { options, calls, published } = connection(stale, next);
  expect(await recoverConnectedMatch(options)).toBe("live");
  expect(published).toEqual([{ snapshot: next, cursor: null }]);
  expect(calls).toEqual([resume, read]);
});

test("individually parseable cursors cannot change the board or advance recovery on a different frontier", async () => {
  const valid = cursorOf(next);
  for (const cursor of [
    previous,
    cursorOf(foreign),
    { ...valid, throughEventSequence: "11" },
    { ...valid, basis: { ...valid.basis, gameId: other } },
    { ...valid, basis: { ...valid.basis, contextId: other } },
    { ...valid, basis: { ...valid.basis, epoch: "99" } },
  ]) {
    const { options, published } = connection(success(next, cursor), foreign);
    expect(await recoverConnectedMatch(options)).toBe("retry");
    expect(published).toHaveLength(0);
  }
});

test("a consistent reconnect resumes directly, while a newer concurrent read or cleanup wins", async () => {
  const { options, calls, published, controller } = connection(
    success(next),
    next,
  );
  expect(await recoverConnectedMatch(options)).toBe("live");
  expect(calls).toEqual([resume]);
  expect(published).toEqual([{ snapshot: next, cursor: cursorOf(next) }]);
  let latest = current;
  const late = recoverConnectedMatch({ ...options, current: () => latest });
  latest = board("11");
  expect(await late).toBe("retry");
  const canceled = recoverConnectedMatch(options);
  controller.abort();
  expect(await canceled).toBe("retry");
  expect(published).toHaveLength(1);
});

test("only a confirmed superseded game view closes the old table after an update", async () => {
  for (const [data, expected] of [
    [{ game: "superseded" }, "superseded"],
    [{ game: "unavailable" }, "ended"],
    [{ game: "superseded", session: "unauthorized" }, "ended"],
    [{ basis: "stale" }, "retry"],
  ] as const) {
    const { options, published } = connection(null, current);
    const api = ApplicationApi.create("https://api.example", async () =>
      Response.json({ status: "fail", data }, { status: 410 }),
    )!;
    expect(await recoverConnectedMatch({ ...options, api, cursor: null })).toBe(expected);
    expect(published).toHaveLength(0);
  }
});

test("denied reconnects stop, expired cursors require a fresh view, and neither sends a command", async () => {
  const denied = connection(
    { status: "fail", data: { session: "unauthorized" } },
    next,
  );
  expect(await recoverConnectedMatch(denied.options)).toBe("ended");
  expect(denied.calls).toEqual([resume]);
  expect(denied.published).toHaveLength(0);
  const expired = connection(
    { status: "fail", data: { cursor: "unavailable" } },
    current,
  );
  expect(await recoverConnectedMatch(expired.options)).toBe("live");
  expect(expired.calls).toEqual([resume, read]);
  expect(expired.published).toEqual([{ snapshot: current, cursor: null }]);
});

test("stream frames may refresh an equal revision but never cross viewers or rewind a command read", () => {
  const target = { gameId, contextId };
  expect(checkConnectedView(target, current, previous, current, previous)).toBe(
    "current",
  );
  expect(checkConnectedView(target, next, previous, current, previous)).toBe(
    "stale",
  );
  expect(
    checkConnectedView(target, current, null, foreign, cursorOf(foreign)),
  ).toBe("invalid");
  expect(
    checkConnectedView(
      target,
      null,
      null,
      { ...next, basis: { ...next.basis, gameId: other } },
      null,
    ),
  ).toBe("invalid");
  expect(
    checkConnectedView(
      target,
      current,
      null,
      { ...next, throughEventSequence: "8" },
      null,
    ),
  ).toBe("stale");
});

test("command-view inline snapshot short-circuits with zero grace wait and zero fallback POST /view", async () => {
  let latest: PlayerSnapshot = current;
  let awaiting: AwaitingViewHandle | null = null;
  let gameViewCalls = 0;
  let receivedDelivery: string | undefined;
  const started = performance.now();
  const result = await syncAcceptedCommandView({
    api: {
      gameView: async () => {
        gameViewCalls += 1;
        return { status: "success", data: next };
      },
    },
    bearer: "owner",
    target: { gameId, contextId },
    current,
    accepted: next.basis,
    inlineSnapshot: next,
    isLive: () => true,
    latestSnapshot: () => latest,
    receiveSnapshot: (snap, delivery) => {
      receivedDelivery = delivery;
      latest = snap;
      return snap;
    },
    setAwaitingView: (h) => {
      awaiting = h;
    },
    getAwaitingView: () => awaiting,
    graceMs: 500,
  });
  const elapsed = performance.now() - started;
  expect(result.synced).toBe(true);
  expect(result.snapshot).toBe(next);
  expect(receivedDelivery).toBe("command");
  expect(gameViewCalls).toBe(0);
  expect(awaiting).toBeNull();
  expect(elapsed).toBeLessThan(100);
});

test("missing inline snapshot wakes immediately on SSE push without firing POST /view", async () => {
  let latest: PlayerSnapshot = current;
  let awaiting: AwaitingViewHandle | null = null;
  let gameViewCalls = 0;
  const started = performance.now();
  const syncPromise = syncAcceptedCommandView({
    api: {
      gameView: async () => {
        gameViewCalls += 1;
        return { status: "success", data: next };
      },
    },
    bearer: "owner",
    target: { gameId, contextId },
    current,
    accepted: next.basis,
    inlineSnapshot: undefined,
    isLive: () => true,
    latestSnapshot: () => latest,
    receiveSnapshot: (snap) => {
      latest = snap;
      return snap;
    },
    setAwaitingView: (h) => {
      awaiting = h;
    },
    getAwaitingView: () => awaiting,
    graceMs: 400,
  });
  // Simulate live SSE frame arriving after 15ms.
  await new Promise((r) => setTimeout(r, 15));
  latest = next;
  const activeHandle = awaiting as AwaitingViewHandle | null;
  activeHandle?.onCovered?.();
  const result = await syncPromise;
  const elapsed = performance.now() - started;
  expect(result.synced).toBe(true);
  expect(result.snapshot).toBe(next);
  expect(gameViewCalls).toBe(0);
  expect(awaiting).toBeNull();
  expect(elapsed).toBeLessThan(200);
});

test("missing inline snapshot falls back crisply to POST /view after grace window and cleans up on abort", async () => {
  expect(COMMAND_SYNC_SSE_GRACE_MS).toBeLessThanOrEqual(150);
  let latest: PlayerSnapshot = current;
  let awaiting: AwaitingViewHandle | null = null;
  let gameViewCalls = 0;
  const fallback = await syncAcceptedCommandView({
    api: {
      gameView: async () => {
        gameViewCalls += 1;
        return { status: "success", data: next };
      },
    },
    bearer: "owner",
    target: { gameId, contextId },
    current,
    accepted: next.basis,
    inlineSnapshot: undefined,
    isLive: () => true,
    latestSnapshot: () => latest,
    receiveSnapshot: (snap) => {
      latest = snap;
      return snap;
    },
    setAwaitingView: (h) => {
      awaiting = h;
    },
    getAwaitingView: () => awaiting,
    graceMs: 25,
  });
  expect(fallback.synced).toBe(true);
  expect(fallback.snapshot).toBe(next);
  expect(gameViewCalls).toBe(1);
  expect(awaiting).toBeNull();

  // Aborting during the grace wait cancels immediately and skips POST /view.
  latest = current;
  let abortedCalls = 0;
  const abortController = new AbortController();
  const abortedPromise = syncAcceptedCommandView({
    api: {
      gameView: async () => {
        abortedCalls += 1;
        return { status: "success", data: next };
      },
    },
    bearer: "owner",
    target: { gameId, contextId },
    current,
    accepted: next.basis,
    inlineSnapshot: undefined,
    isLive: () => true,
    latestSnapshot: () => latest,
    receiveSnapshot: (snap) => snap,
    setAwaitingView: (h) => {
      awaiting = h;
    },
    getAwaitingView: () => awaiting,
    signal: abortController.signal,
    graceMs: 500,
  });
  await new Promise((r) => setTimeout(r, 10));
  abortController.abort();
  const aborted = await abortedPromise;
  expect(aborted.synced).toBe(false);
  expect(abortedCalls).toBe(0);
  expect(awaiting).toBeNull();
});

test("a rejected cursor stays retired when the first full read times out", async () => {
  const { options, calls } = connection(
    { status: "fail", data: { cursor: "unavailable" } },
    next,
  );
  let cursor: PlayerCursor | null = previous;
  let failed = false;
  const attempt = () =>
    recoverConnectedMatch({
      ...options,
      cursor,
      discardCursor: (rejected: PlayerCursor) => {
        if (cursor === rejected) cursor = null;
      },
      api: {
        gameReconnect: options.api.gameReconnect.bind(options.api),
        gameView: async (...args) => {
          if (!failed) {
            failed = true;
            return {
              status: "error",
              code: "unavailable",
              message: "temporarily unavailable",
            };
          }
          return options.api.gameView(...args);
        },
      },
    });
  expect(await attempt()).toBe("retry");
  expect(await attempt()).toBe("live");
  expect(calls).toEqual([resume, read]);
});
