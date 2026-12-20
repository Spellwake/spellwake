import { describe, expect, test } from "bun:test";
import { previewSnapshot, previewResponses } from "./preview-table";
import { viewingPriority, viewingSnapshot } from "./replay-sources";
import { browsePile } from "./browsed-pile";
import type { PlayerVisibleEvent } from "@spellwake/application-contracts";
import {
  historyQuery,
  nextTurn,
  previousTurn,
  replayRequest,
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
