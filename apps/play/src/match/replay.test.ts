import { describe, expect, spyOn, test } from "bun:test";
import { ApplicationApi } from "../data/application-api";
import { previewSnapshot, previewResponses } from "./preview-table";
import { viewingPriority, viewingSnapshot } from "./replay-sources";
import { browsePile } from "./browsed-pile";
import {
  playerReplayFrameSchema,
  playerHistoryPageSchema,
  type PlayerReplayFrame,
  type PlayerVisibleEvent,
} from "@spellwake/application-contracts";
import {
  historyQuery,
  nextTurn,
  previousTurn,
  readReplayFrame,
  readReplayTimeline,
  replayForwardFromSequence,
  replayRequest,
  replayFrameKey,
  mayKeepReplayFrame,
  timeline,
} from "./replay";

const GAME = "11111111-1111-4111-8111-111111111111";
const CONTEXT = "22222222-2222-4222-8222-222222222222";
const SEAT = "33333333-3333-4333-8333-333333333333";

/** An event as the timeline reads it: its sequence and whether it starts a turn. */
function event(sequence: number, turn: number | null): PlayerVisibleEvent {
  return {
    eventSequence: String(sequence),
    changes:
      turn === null
        ? [{ kind: "life", seatId: SEAT, before: "20", after: "19" }]
        : [
            {
              kind: "turn",
              turn: {
                number: String(turn),
                activeSeatIds: [SEAT],
                prioritySeatIds: [SEAT],
                phase: "beginning",
                step: "untap",
              },
            },
          ],
  } as unknown as PlayerVisibleEvent;
}

describe("the requests a replay sends", () => {
  const frame = replayRequest({
    gameId: GAME, contextId: CONTEXT, atEventSequence: "12",
    perspectiveSeatId: SEAT, everyHand: true,
  })!;

  function response(): PlayerReplayFrame {
    const view = previewSnapshot(2);
    const viewerSeatId = view.viewerSeatId;
    const basis = { ...view.basis, gameId: GAME, contextId: CONTEXT };
    const earlier = { ...basis, revision: "1" };
    return {
      request: { ...frame, perspectiveSeatId: viewerSeatId },
      releaseId: "44444444-4444-4444-8444-444444444444",
      schemaRevision: "spellwake-replay-v2",
      snapshot: { ...view, basis, throughEventSequence: "12" },
      history: {
        query: { ...frame.history }, viewerSeatId,
        events: [{ basis: { ...earlier }, viewerSeatId, eventSequence: "1",
          changes: [{ kind: "life", seatId: viewerSeatId, before: "20", after: "19" }] }],
        scannedThrough: { basis: earlier, viewerSeatId, throughEventSequence: "1", token: "first" },
        hasMore: true,
      },
    };
  }

  test("the larger decoded response budget applies only to completed disclosure", async () => {
    const mib = 1024 * 1024;
    for (const [mode, size, expected] of [
      ["historical-seat", mib + 1, "error"],
      ["completed-full-information", mib + 1, "success"],
      ["completed-full-information", 2 * mib + 1, "error"],
    ] as const) {
      const data = response();
      data.request.mode = mode;
      const body = JSON.stringify({ status: "success", data });
      const padding = " ".repeat(size - new TextEncoder().encode(body).length);
      const api = ApplicationApi.create("https://api.example", async () => new Response(body + padding))!;
      expect((await api.gameReplay("session", data.request)).status).toBe(expected);
    }
  });

  test("accepts either requested perspective with a history scan earlier than the selected frame", async () => {
    for (const mode of ["historical-seat", "completed-full-information"] as const) {
      const data = response();
      data.request.mode = mode;
      const api = ApplicationApi.create("https://api.example", async () =>
        Response.json({ status: "success", data }))!;
      const snapshot = await readReplayFrame(api, "session", data.request,
        new AbortController().signal, () => { throw new Error("unexpected switch"); });
      expect(snapshot).toEqual(data.snapshot);
    }
  });

  test("a validly shaped response cannot supply a different replay or disclosure to the cache", async () => {
    const changes: ((data: PlayerReplayFrame) => void)[] = [
      data => { data.request.mode = "historical-seat"; },
      data => { data.request.gameId = CONTEXT; },
      data => { data.request.contextId = GAME; },
      data => { data.request.perspectiveSeatId = SEAT; },
      data => { data.request.atEventSequence = "11"; },
      data => { data.request.history = { ...data.request.history, limit: "2" }; },
      data => { data.snapshot.basis.gameId = CONTEXT; },
      data => { data.snapshot.basis.contextId = GAME; },
      data => { data.snapshot.viewerSeatId = SEAT; },
      data => { data.snapshot.throughEventSequence = "11"; },
      data => { data.history.query.contextId = GAME; },
      data => { data.history.viewerSeatId = SEAT; },
      data => { data.history.scannedThrough.viewerSeatId = SEAT; },
      data => { data.history.scannedThrough.basis.gameId = CONTEXT; },
      data => { data.history.scannedThrough.throughEventSequence = "13"; },
      data => { data.history.scannedThrough.throughEventSequence = "12"; },
      data => { data.history.scannedThrough.basis.revision = "13"; },
      data => { data.history.events[0]!.viewerSeatId = SEAT; },
      data => { data.history.events[0]!.eventSequence = "2"; },
      data => { data.history.events[0]!.basis.revision = "2"; },
    ];
    const original = response().request;
    for (const change of changes) {
      const data = response();
      change(data);
      expect(playerReplayFrameSchema.safeParse(data).success).toBe(true);
      const api = ApplicationApi.create("https://api.example", async () =>
        Response.json({ status: "success", data }))!;
      let switched = false;
      await expect(readReplayFrame(api, "session", original, new AbortController().signal,
        () => { switched = true; })).rejects.toThrow("Step unavailable.");
      expect(switched).toBe(false);
    }
    const full = response();
    const api = ApplicationApi.create("https://api.example", async () =>
      Response.json({ status: "success", data: full }))!;
    await expect(readReplayFrame(api, "session", { ...original, mode: "historical-seat" },
      new AbortController().signal, () => { throw new Error("unexpected switch"); }))
      .rejects.toThrow("Step unavailable.");
  });

  test("a canceled read cannot return a late success or change disclosure", async () => {
    const data = response();
    const controller = new AbortController();
    const api = ApplicationApi.create("https://api.example", async () => {
      controller.abort(new Error("Canceled replay"));
      return Response.json({ status: "success", data });
    })!;
    await expect(readReplayFrame(api, "session", data.request, controller.signal,
      () => { throw new Error("unexpected switch"); })).rejects.toThrow("Canceled replay");
  });

  test("timeout, transport failure and non-disclosure errors never request a second perspective", async () => {
    for (const failure of [
      new DOMException("deadline", "TimeoutError"),
      new TypeError("transport"),
      { status: "error", code: "unavailable", message: "Try again." },
      { status: "fail", data: { atEventSequence: "unavailable" } },
      { status: "fail", data: { mode: "invalid" } },
    ]) {
      let calls = 0;
      const api = ApplicationApi.create("https://api.example", async () => {
        calls++;
        if (failure instanceof Error) throw failure;
        return Response.json(failure, { status: 409 });
      })!;
      let switched = false;
      await expect(readReplayFrame(api, "session", frame, new AbortController().signal,
        () => { switched = true; })).rejects.toThrow("Step unavailable.");
      expect(switched).toBe(false);
      expect(calls).toBe(1);
    }
  });

  test("only an explicit refusal of the current full replay can switch to the seat view", async () => {
    for (const mode of ["completed-full-information", "historical-seat"] as const) {
      for (const canceled of [false, true]) {
        const controller = new AbortController();
        const api = ApplicationApi.create("https://api.example", async () => {
          if (canceled) controller.abort(new Error("Canceled replay"));
          return Response.json({ status: "fail", data: { mode: "unavailable" } }, { status: 409 });
        })!;
        let switches = 0;
        await expect(readReplayFrame(api, "session", { ...frame, mode }, controller.signal,
          () => { switches++; })).rejects.toThrow(canceled ? "Canceled replay" : "Step unavailable.");
        expect(switches).toBe(!canceled && mode === "completed-full-information" ? 1 : 0);
      }
    }
  });

  test("slow local archive publication gets a bounded deadline without extending hosted requests", async () => {
    const timeout = spyOn(AbortSignal, "timeout");
    try {
      for (const [origin, minutes] of [
        ["http://127.0.0.1:8080", 20], ["http://[::1]:8080", 20],
        ["https://127.0.0.1.example", 2], ["https://api.example", 2],
      ] as const) {
        const api = ApplicationApi.create(origin, async () =>
          Response.json({ status: "fail", data: { mode: "unavailable" } }))!;
        await api.gameReplay("session", frame);
        expect(timeout).toHaveBeenLastCalledWith(minutes * 60_000);
      }
    } finally {
      timeout.mockRestore();
    }
  });

  test("read history from the start, a hundred events a page", () => {
    expect(
      historyQuery({ gameId: GAME, contextId: CONTEXT, cursor: null }),
    ).toEqual({
      gameId: GAME,
      contextId: CONTEXT,
      cursor: null,
      limit: "100",
    });
  });

  const historyUnavailable = () => Response.json({
    status: "error", code: "unavailable", message: "Application service is temporarily unavailable",
  }, { status: 503 });

  test("a transient history outage retries only the current page with the same session", async () => {
    const first = response().history;
    first.query.limit = "100";
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: first.viewerSeatId };
    const basis = { ...first.scannedThrough.basis, revision: "2" };
    const last = {
      ...first, hasMore: false, query: { ...first.query, cursor: first.scannedThrough },
      scannedThrough: { ...first.scannedThrough, basis, throughEventSequence: "2", token: "last" },
      events: [{ ...first.events[0]!, basis, eventSequence: "2" }],
    };
    const requests: unknown[] = [];
    const api = ApplicationApi.create("https://api.example", async (url, init) => {
      requests.push([url, new Headers(init?.headers).get("authorization"), JSON.parse(String(init?.body))]);
      if (requests.length === 2) return historyUnavailable();
      return Response.json({ status: "success", data: requests.length === 1 ? first : last });
    })!;
    const line = await readReplayTimeline(api, "session", game, new AbortController().signal);
    expect(line.steps).toEqual(["1", "2"]);
    expect(requests).toEqual([first, last, last].map(page =>
      ["https://api.example/v1/games/" + GAME + "/history", "Bearer session", page.query]));
  });

  test("the entire timeline has one retry, even when later pages also fail", async () => {
    const first = response().history;
    first.query.limit = "100";
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: first.viewerSeatId };
    let calls = 0;
    const api = ApplicationApi.create("https://api.example", async () =>
      ++calls === 2 ? Response.json({ status: "success", data: first }) : historyUnavailable())!;
    await expect(readReplayTimeline(api, "session", game, new AbortController().signal))
      .rejects.toThrow("History unavailable.");
    expect(calls).toBe(3);
  });

  test("a successful retry cannot substitute another viewer's history", async () => {
    const data = response().history;
    data.query.limit = "100";
    data.hasMore = false;
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: SEAT };
    expect(data.viewerSeatId).not.toBe(SEAT);
    let calls = 0;
    const api = ApplicationApi.create("https://api.example", async () =>
      ++calls === 1 ? historyUnavailable() : Response.json({ status: "success", data }))!;
    await expect(readReplayTimeline(api, "session", game, new AbortController().signal))
      .rejects.toThrow("History does not match this replay.");
    expect(calls).toBe(2);
  });

  test("cancellation, refusals and other errors never retry history", async () => {
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: SEAT };
    for (const [status, body] of [
      [401, { status: "fail", data: { session: "unauthorized" } }],
      [404, { status: "fail", data: { game: "unavailable" } }],
      [409, { status: "fail", data: { cursor: "unavailable" } }],
      [500, { status: "error", code: "other", message: "Read failed." }],
      [503, null],
    ] as const) {
      const controller = new AbortController();
      let calls = 0;
      const api = ApplicationApi.create("https://api.example", async () => {
        calls++;
        if (body) return Response.json(body, { status });
        controller.abort(new Error("Canceled history"));
        return historyUnavailable();
      })!;
      await expect(readReplayTimeline(api, "session", game, controller.signal))
        .rejects.toThrow(body ? "History unavailable." : "Canceled history");
      expect(calls).toBe(1);
    }
  });

  test("a short 101st page still reaches resolution, even across sparse scans", async () => {
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: SEAT };
    let calls = 0;
    const line = await readReplayTimeline({ gameHistory: async (_, query) => {
      expect(query.cursor?.throughEventSequence ?? "0").toBe(String(calls));
      const eventSequence = String(++calls);
      const basis = { ...previewSnapshot(2).basis, gameId: GAME, contextId: CONTEXT, revision: eventSequence };
      const data = playerHistoryPageSchema.parse({
        query, viewerSeatId: SEAT, hasMore: calls < 101,
        scannedThrough: { basis, viewerSeatId: SEAT, throughEventSequence: eventSequence, token: "scan-" + calls },
        events: calls === 50 ? [] : [{
          basis, viewerSeatId: SEAT, eventSequence,
          changes: calls === 101 ? [{ kind: "stack", entries: [] }] : event(calls, calls === 1 ? 1 : null).changes,
        }],
      });
      return { status: "success" as const, data };
    } }, "session", game, new AbortController().signal);
    expect(calls).toBe(101);
    expect(line.steps).toHaveLength(100);
    expect(line.steps.at(-1)).toBe("101");
    expect(line.turnStarts).toEqual([0]);
  });

  test("a repeated cursor or a different viewer fails the whole replay read", async () => {
    const game = { gameId: GAME, contextId: CONTEXT, viewerSeatId: SEAT };
    for (const mismatch of [false, true]) {
      let calls = 0;
      await expect(readReplayTimeline({ gameHistory: async (_, query) => {
        calls++;
        const data = response().history;
        data.query = query;
        data.viewerSeatId = SEAT;
        data.scannedThrough.viewerSeatId = mismatch && calls === 2 ? CONTEXT : SEAT;
        data.events = [];
        data.hasMore = calls < 3;
        return { status: "success" as const, data };
      } }, "session", game, new AbortController().signal)).rejects.toThrow(
        mismatch ? "History does not match this replay." : "History cursor did not advance.",
      );
      expect(calls).toBe(2);
    }
  });

  test("ask for the table after one event, from the player's seat or with every hand", () => {
    const own = replayRequest({
      gameId: GAME,
      contextId: CONTEXT,
      atEventSequence: "12",
      perspectiveSeatId: SEAT,
      everyHand: false,
    });
    expect(own).toMatchObject({
      atEventSequence: "12",
      mode: "historical-seat",
    });
    expect(own?.history).toEqual({
      gameId: GAME,
      contextId: CONTEXT,
      cursor: null,
      limit: "1",
    });
    expect(
      replayRequest({
        gameId: GAME,
        contextId: CONTEXT,
        atEventSequence: "12",
        perspectiveSeatId: SEAT,
        everyHand: true,
      })?.mode,
    ).toBe("completed-full-information");
  });

  test("are not made where the contract would refuse them", () => {
    expect(
      replayRequest({
        gameId: "not-a-game",
        contextId: CONTEXT,
        atEventSequence: "1",
        perspectiveSeatId: SEAT,
        everyHand: false,
      }),
    ).toBeNull();
  });
});

describe("a game's steps", () => {
  const line = timeline([
    event(5, null),
    event(1, 1),
    event(2, null),
    event(3, 2),
    event(4, null),
    event(3, 2),
    event(6, 3),
  ]);

  test("are its events in order, each once, with where each turn begins", () => {
    expect(line.steps).toEqual(["1", "2", "3", "4", "5", "6"]);
    expect(line.turnStarts).toEqual([0, 2, 5]);
  });

  test("jump to the next turn, or to the end after the last", () => {
    expect(nextTurn(line, 0)).toBe(2);
    expect(nextTurn(line, 3)).toBe(5);
    expect(nextTurn(line, 5)).toBe(5);
  });

  test("jump back to the turn's start, or to the turn before from its start", () => {
    expect(previousTurn(line, 4)).toBe(2);
    expect(previousTurn(line, 2)).toBe(0);
    expect(previousTurn(line, 0)).toBe(0);
  });
});

test("viewing preserves the projected stack and cards without offering game actions", () => {
  const frame = previewResponses(previewSnapshot());
  const source = {
    ...frame,
    planechase: { canRoll: true, lastRoll: "chaos" as const, nextRollCost: 1, deckSize: 39 },
    landPlayOffers: ["land"],
    actionOffers: [{ action: { kind: "discard-special-action" as const, source: "spell" } }],
    hasPriorityAction: true,
    turn: { ...frame.turn!, prioritySeatIds: [frame.viewerSeatId] },
  };
  const watch = viewingSnapshot(source);
  expect(watch.visibleObjects).toBe(source.visibleObjects);
  expect(watch.stack).toBe(source.stack);
  expect(watch.stack.length).toBeGreaterThan(0);
  expect(watch.turn?.prioritySeatIds).toEqual([]);
  expect(watch.decisions).toEqual([]);
  expect(watch.castOffers).toEqual([]);
  expect(watch.actionOffers).toEqual([]);
  expect(source.actionOffers).toHaveLength(1);
  expect(watch.landPlayOffers).toEqual([]);
  expect(watch.hasPriorityAction).toBe(false);
  expect(watch.planechase).toEqual({ ...source.planechase, canRoll: false });
  expect(source.planechase.canRoll).toBe(true);
  expect(source.turn.prioritySeatIds).toEqual([frame.viewerSeatId]);
});

test("watchers see named pass holders only from the authorized frame", () => {
  const frame = previewSnapshot(6);
  const names = new Map([["a", "Ally"], ["b", "Teammate"]]);
  const turn = { ...frame.turn!, prioritySeatIds: ["a", "b"] };
  expect(viewingPriority({ ...frame, turn }, names)).toBe("Priority · Ally, Teammate");
  expect(viewingPriority({ ...frame, turn: { ...turn, prioritySeatIds: ["b"] } }, names))
    .toBe("Priority · Teammate");
  expect(viewingPriority({ ...frame, turn }, new Map())).toBeNull();
  expect(viewingPriority({ ...frame, turn: null }, names)).toBeNull();
  expect(viewingPriority(viewingSnapshot({ ...frame, turn }), names)).toBeNull();
});

test("a spectator camera seat is not the viewer's own library", () => {
  const frame = viewingSnapshot(previewSnapshot());
  const seatId = frame.viewerSeatId;
  const pile = { seatId, zone: "library" } as const;
  const names = new Map([[seatId, "Meridian"]]);
  expect(browsePile(frame, pile, names).title).toBe("Your library");
  expect(browsePile(frame, pile, names, undefined, true).title).toContain(
    "Meridian",
  );
});

test("a pending replay seek retains only a frame for the same disclosure scope", () => {
  const next = replayFrameKey("account", "game", "context", "seat", "13", true);
  const previous = replayFrameKey("account", "game", "context", "seat", "12", true);
  expect(mayKeepReplayFrame(previous, next)).toBe(true);
  const forwardNext = replayFrameKey("account", "game", "context", "seat", "13", true, "12");
  expect(mayKeepReplayFrame(previous, forwardNext)).toBe(true);
  expect(forwardNext).not.toEqual(next);
  for (const i of [1, 2, 3, 4]) {
    expect(mayKeepReplayFrame(previous.map((part, index) => index === i ? "other" : part), next)).toBe(false);
  }
  expect(mayKeepReplayFrame(previous, replayFrameKey("account", "game", "context", "seat", "13", false))).toBe(false);
  expect(mayKeepReplayFrame(previous, replayFrameKey("account", "game", "context", "seat", null, true))).toBe(false);
});

test("forward replay requests carry fromEventSequence only on strict adjacent single steps", () => {
  const steps = ["1", "2", "3", "5"];
  expect(replayForwardFromSequence(steps, null, 0)).toBeNull();
  expect(replayForwardFromSequence(steps, 0, 1)).toBe("1");
  expect(replayForwardFromSequence(steps, 1, 2)).toBe("2");
  // Backward seek, same step, jump, or silent-event gap all omit fromEventSequence.
  expect(replayForwardFromSequence(steps, 2, 1)).toBeNull();
  expect(replayForwardFromSequence(steps, 1, 1)).toBeNull();
  expect(replayForwardFromSequence(steps, 0, 2)).toBeNull();
  expect(replayForwardFromSequence(steps, 2, 3)).toBeNull();

  const forwardReq = replayRequest({
    gameId: GAME,
    contextId: CONTEXT,
    atEventSequence: "13",
    fromEventSequence: "12",
    perspectiveSeatId: SEAT,
    everyHand: true,
  });
  expect(forwardReq?.fromEventSequence).toBe("12");
  const seekReq = replayRequest({
    gameId: GAME,
    contextId: CONTEXT,
    atEventSequence: "13",
    fromEventSequence: null,
    perspectiveSeatId: SEAT,
    everyHand: true,
  });
  expect(seekReq?.fromEventSequence).toBeUndefined();
});
