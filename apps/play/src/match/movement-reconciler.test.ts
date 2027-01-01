import { describe, expect, test } from "bun:test";
import type {
  PlayerMovementBatch,
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { MovementReconciler, movementFrameForDisplay } from "./movement-reconciler";

type PlayerStackEntry = PlayerSnapshot["stack"][number];

const GAME_ID = "00000000-0000-4000-8000-000000000010";
const CONTEXT_ID = "00000000-0000-4000-8000-000000000020";
const SEAT_A = "00000000-0000-4000-8000-000000000001";
const SEAT_B = "00000000-0000-4000-8000-000000000002";

function makeObject(
  handle: string,
  name: string,
  zone: string,
  ownerSeatId = SEAT_A,
  controllerSeatId: string | null = SEAT_A,
): PlayerObject {
  return {
    handle,
    zone,
    ownerSeatId,
    controllerSeatId,
    identity: {
      kind: "known",
      definitionId: null,
      printingId: null,
      characteristics: {
        name,
        typeLine: "Creature",
        rulesText: "",
        manaCost: "{2}{U}",
        printedPower: "2",
        printedToughness: "2",
        printedLoyalty: null,
      },
      currentNames: [name],
    },
    publicProperties: null,
    tapped: false,
    damageMarked: "0",
    counters: [],
    abilities: [],
    attachedTo: null,
  };
}

function makeSnapshot(opts: {
  revision: number;
  seq: number;
  objects?: PlayerObject[];
  stack?: PlayerStackEntry[];
  movements?: PlayerMovementBatch;
  viewerSeatId?: string;
}): PlayerSnapshot {
  return {
    basis: {
      gameId: GAME_ID,
      contextId: CONTEXT_ID,
      epoch: "0",
      revision: String(opts.revision),
    },
    viewerSeatId: opts.viewerSeatId ?? SEAT_A,
    players: [],
    turn: null,
    visibleObjects: opts.objects ?? [],
    zones: [],
    stack: opts.stack ?? [],
    decisions: [],
    ...(opts.movements ? { movements: opts.movements } : {}),
    throughEventSequence: String(opts.seq),
  };
}

describe("MovementReconciler", () => {
  test("preserves exact VisualCardId for foil Wind Drake across hand -> stack -> battlefield -> graveyard handle rotations", () => {
    const reconciler = new MovementReconciler();

    // Seq 1: Wind Drake in hand (H1)
    const snap1 = makeSnapshot({
      revision: 1,
      seq: 1,
      objects: [makeObject("n1.h1", "Wind Drake", "z.hand.a")],
    });
    const frame1 = reconciler.reconcile(snap1, { delivery: "live" });
    expect(frame1.continuityMode).toBe("snapshot-reset");
    const drakeVisualId = frame1.objectVisualIds.get("n1.h1");
    expect(drakeVisualId).toBeDefined();

    // Seq 2: Cast onto stack (H1 -> H2 + stack S1)
    const snap2 = makeSnapshot({
      revision: 2,
      seq: 2,
      objects: [makeObject("n1.h2", "Wind Drake", "z.stack")],
      stack: [
        {
          handle: "n1.s1",
          controllerSeatId: SEAT_A,
          sourceObject: "n1.h2",
          label: "Wind Drake",
          targets: [],
          unavailableTargets: "0",
        },
      ],
      movements: {
        fromEventSequence: "1",
        toEventSequence: "2",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "2",
            batchId: "ev-2-1",
            category: "stack",
            reason: "cast-announce",
            sources: [
              {
                handle: "n1.h1",
                zone: "hand",
                ownerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                handle: "n1.h2",
                stackHandle: "n1.s1",
                zone: "stack",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: false,
          },
        ],
      },
    });
    const frame2 = reconciler.reconcile(snap2, { delivery: "command" });
    expect(frame2.continuityMode).toBe("forward");
    expect(frame2.objectVisualIds.get("n1.h2")).toBe(drakeVisualId);
    expect(frame2.stackVisualIds.get("n1.s1")).toBe(drakeVisualId);
    expect(frame2.events[0]?.sources[0]?.visualId).toBe(drakeVisualId);
    expect(frame2.events[0]?.destinations[0]?.visualId).toBe(drakeVisualId);

    // Duplicate SSE delivery of seq 2 must deduplicate cleanly without re-emitting events.
    const dup2 = reconciler.reconcile(snap2, { delivery: "stream" });
    expect(dup2.deduplicated).toBe(true);
    expect(dup2.events).toHaveLength(0);
    expect(dup2.objectVisualIds.get("n1.h2")).toBe(drakeVisualId);
    expect(movementFrameForDisplay(frame2, dup2)).toBe(frame2);
    const reconnected = { ...dup2, delivery: "reconnect" as const };
    expect(movementFrameForDisplay(frame2, reconnected)).toBe(reconnected);
    const rotated = { ...dup2, objectVisualIds: new Map() };
    expect(movementFrameForDisplay(frame2, rotated)).toBe(rotated);

    // Seq 3: Resolves onto battlefield (H2 -> H3)
    const snap3 = makeSnapshot({
      revision: 3,
      seq: 3,
      objects: [makeObject("n1.h3", "Wind Drake", "z.bf")],
      movements: {
        fromEventSequence: "2",
        toEventSequence: "3",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "3",
            batchId: "ev-3-1",
            category: "zone",
            reason: "resolve-permanent",
            sources: [
              {
                handle: "n1.h2",
                stackHandle: "n1.s1",
                zone: "stack",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                handle: "n1.h3",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: false,
          },
        ],
      },
    });
    const frame3 = reconciler.reconcile(snap3, { delivery: "stream" });
    expect(frame3.objectVisualIds.get("n1.h3")).toBe(drakeVisualId);
    expect(frame3.objectVisualIds.has("n1.h2")).toBe(false);

    // Seq 4: Destroyed to graveyard (H3 -> H4)
    const snap4 = makeSnapshot({
      revision: 4,
      seq: 4,
      objects: [makeObject("n1.h4", "Wind Drake", "z.gy.a", SEAT_A, null)],
      movements: {
        fromEventSequence: "3",
        toEventSequence: "4",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "4",
            batchId: "ev-4-1",
            category: "zone",
            reason: "destroy",
            sources: [
              {
                handle: "n1.h3",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                handle: "n1.h4",
                zone: "graveyard",
                ownerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: false,
          },
        ],
      },
    });
    const frame4 = reconciler.reconcile(snap4, { delivery: "stream" });
    expect(frame4.objectVisualIds.get("n1.h4")).toBe(drakeVisualId);
    expect(frame4.events[0]?.sources[0]?.visualId).toBe(drakeVisualId);
    expect(frame4.events[0]?.destinations[0]?.visualId).toBe(drakeVisualId);
  });

  test("preserves distinct VisualCardIds for two identical Islands across handle rotations without swapping", () => {
    const reconciler = new MovementReconciler();

    const snap1 = makeSnapshot({
      revision: 1,
      seq: 1,
      objects: [
        makeObject("n1.isl-a1", "Island", "z.bf"),
        makeObject("n1.isl-b1", "Island", "z.bf"),
      ],
    });
    const f1 = reconciler.reconcile(snap1);
    const idA = f1.objectVisualIds.get("n1.isl-a1")!;
    const idB = f1.objectVisualIds.get("n1.isl-b1")!;
    expect(idA).not.toBe(idB);

    // Island A taps (H_a1 -> H_a2) while Island B stays untapped and rotates (H_b1 -> H_b2).
    const snap2 = makeSnapshot({
      revision: 2,
      seq: 2,
      objects: [
        makeObject("n1.isl-a2", "Island", "z.bf"),
        makeObject("n1.isl-b2", "Island", "z.bf"),
      ],
      movements: {
        fromEventSequence: "1",
        toEventSequence: "2",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "2",
            batchId: "ev-2-1",
            category: "battlefield-state",
            reason: "tap",
            sources: [
              {
                handle: "n1.isl-a1",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                handle: "n1.isl-a2",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: false,
          },
        ],
        handleContinuity: [
          { previousHandle: "n1.isl-b1", currentHandle: "n1.isl-b2" },
        ],
      },
    });
    const f2 = reconciler.reconcile(snap2, { delivery: "command" });
    expect(f2.objectVisualIds.get("n1.isl-a2")).toBe(idA);
    expect(f2.objectVisualIds.get("n1.isl-b2")).toBe(idB);
  });

  test("severs VisualCardId on breaksContinuity: true and keeps anonymous endpoints null", () => {
    const reconciler = new MovementReconciler();

    const snap1 = makeSnapshot({
      revision: 1,
      seq: 1,
      objects: [makeObject("n1.card-1", "Ponder", "z.bf")],
    });
    const f1 = reconciler.reconcile(snap1);
    const beforeId = f1.objectVisualIds.get("n1.card-1")!;

    // Card is shuffled into library and a card is drawn: breaksContinuity MUST sever ID.
    const snap2 = makeSnapshot({
      revision: 2,
      seq: 2,
      objects: [makeObject("n1.card-2", "Ponder", "z.hand.a")],
      movements: {
        fromEventSequence: "1",
        toEventSequence: "2",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "2",
            batchId: "ev-2-1",
            category: "zone",
            reason: "zone-change",
            sources: [
              {
                handle: "n1.card-1",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                positionHint: "unknown",
                count: 1,
              },
            ],
            breaksContinuity: true,
          },
          {
            eventSequence: "2",
            batchId: "ev-2-2",
            category: "hidden",
            reason: "shuffle",
            sources: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                positionHint: "unknown",
                count: 40,
              },
            ],
            destinations: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                positionHint: "unknown",
                count: 40,
              },
            ],
            breaksContinuity: true,
          },
          {
            eventSequence: "2",
            batchId: "ev-2-3",
            category: "zone",
            reason: "draw",
            sources: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                positionHint: "top",
                count: 1,
              },
            ],
            destinations: [
              {
                handle: "n1.card-2",
                zone: "hand",
                ownerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: true,
          },
        ],
      },
    });
    const f2 = reconciler.reconcile(snap2, { delivery: "stream" });
    const afterId = f2.objectVisualIds.get("n1.card-2")!;
    expect(afterId).not.toBe(beforeId);
    expect(f2.events[0]?.destinations[0]?.visualId).toBeNull();
    expect(f2.events[1]?.sources[0]?.visualId).toBeNull();
    expect(f2.events[1]?.destinations[0]?.visualId).toBeNull();
    expect(f2.events[2]?.sources[0]?.visualId).toBeNull();
    expect(f2.events[2]?.destinations[0]?.visualId).toBe(afterId);
  });

  test("handles 1:many Mutate/Meld separation, many:1 merge, and combat-damage without identity swap", () => {
    const reconciler = new MovementReconciler();

    const f1 = reconciler.reconcile(
      makeSnapshot({
        revision: 1,
        seq: 1,
        objects: [
          makeObject("n1.merged", "Gemrazer", "z.bf"),
          makeObject("n1.blocker", "Grizzly Bears", "z.bf", SEAT_B, SEAT_B),
        ],
      }),
    );
    const mergedId = f1.objectVisualIds.get("n1.merged")!;
    const blockerId = f1.objectVisualIds.get("n1.blocker")!;

    // Combat damage between merged and blocker must NOT transfer mergedId onto blocker!
    const f2 = reconciler.reconcile(
      makeSnapshot({
        revision: 2,
        seq: 2,
        objects: [
          makeObject("n1.merged-2", "Gemrazer", "z.bf"),
          makeObject("n1.blocker-2", "Grizzly Bears", "z.bf", SEAT_B, SEAT_B),
        ],
        movements: {
          fromEventSequence: "1",
          toEventSequence: "2",
          continuityMode: "forward",
          events: [
            {
              eventSequence: "2",
              batchId: "ev-2-1",
              category: "combat",
              reason: "combat-damage",
              sources: [
                {
                  handle: "n1.merged-2",
                  zone: "battlefield",
                  ownerSeatId: SEAT_A,
                  controllerSeatId: SEAT_A,
                  visibility: "known",
                },
              ],
              destinations: [
                {
                  handle: "n1.blocker-2",
                  zone: "battlefield",
                  ownerSeatId: SEAT_B,
                  controllerSeatId: SEAT_B,
                  visibility: "known",
                },
              ],
              breaksContinuity: false,
            },
          ],
          handleContinuity: [
            { previousHandle: "n1.merged", currentHandle: "n1.merged-2" },
            { previousHandle: "n1.blocker", currentHandle: "n1.blocker-2" },
          ],
        },
      }),
      { delivery: "stream" },
    );
    expect(f2.objectVisualIds.get("n1.merged-2")).toBe(mergedId);
    expect(f2.objectVisualIds.get("n1.blocker-2")).toBe(blockerId);
    expect(f2.events[0]?.sources[0]?.visualId).toBe(mergedId);
    expect(f2.events[0]?.destinations[0]?.visualId).toBe(blockerId);

    // 1:many split: merged permanent separates into 2 graveyard cards.
    const f3 = reconciler.reconcile(
      makeSnapshot({
        revision: 3,
        seq: 3,
        objects: [
          makeObject("n1.part-1", "Gemrazer", "z.gy.a", SEAT_A, null),
          makeObject("n1.part-2", "Pollywog Symbiote", "z.gy.a", SEAT_A, null),
        ],
        movements: {
          fromEventSequence: "2",
          toEventSequence: "3",
          continuityMode: "forward",
          events: [
            {
              eventSequence: "3",
              batchId: "ev-3-1",
              category: "relationship",
              reason: "separate",
              sources: [
                {
                  handle: "n1.merged-2",
                  zone: "battlefield",
                  ownerSeatId: SEAT_A,
                  controllerSeatId: SEAT_A,
                  visibility: "known",
                },
              ],
              destinations: [
                {
                  handle: "n1.part-1",
                  zone: "graveyard",
                  ownerSeatId: SEAT_A,
                  visibility: "known",
                },
                {
                  handle: "n1.part-2",
                  zone: "graveyard",
                  ownerSeatId: SEAT_A,
                  visibility: "known",
                },
              ],
              breaksContinuity: false,
            },
          ],
        },
      }),
      { delivery: "stream" },
    );
    expect(f3.objectVisualIds.get("n1.part-1")).toBe(mergedId);
    const part2Id = f3.objectVisualIds.get("n1.part-2")!;
    expect(part2Id).toBeDefined();
    expect(part2Id).not.toBe(mergedId);
  });

  test("detects sequence gaps, ignores stale live frames, and distinguishes replay seeks from forward transitions", () => {
    const reconciler = new MovementReconciler();

    reconciler.reconcile(
      makeSnapshot({
        revision: 5,
        seq: 5,
        objects: [makeObject("n1.a", "Forest", "z.bf")],
      }),
      { delivery: "live" },
    );

    // Stale live snapshot (seq 4 < 5) is ignored cleanly.
    const stale = reconciler.reconcile(
      makeSnapshot({
        revision: 4,
        seq: 4,
        objects: [makeObject("n1.old", "Forest", "z.bf")],
      }),
      { delivery: "stream" },
    );
    expect(stale.applied).toBe(false);
    expect(stale.deduplicated).toBe(true);
    expect(reconciler.visualIdForObject("n1.a")).toBeDefined();

    // Gap (seq 5 -> seq 9 with fromEventSequence 8) falls back cleanly to snapshot-reset.
    const gapped = reconciler.reconcile(
      makeSnapshot({
        revision: 9,
        seq: 9,
        objects: [makeObject("n1.b", "Forest", "z.bf")],
        movements: {
          fromEventSequence: "8",
          toEventSequence: "9",
          continuityMode: "forward",
          events: [],
        },
      }),
      { delivery: "stream" },
    );
    expect(gapped.applied).toBe(true);
    expect(gapped.continuityMode).toBe("snapshot-reset");
    expect(gapped.events).toHaveLength(0);

    // Replay backward seek (seq 9 -> seq 3) produces replay-seek with zero invented transitions.
    const seek = reconciler.reconcile(
      makeSnapshot({
        revision: 3,
        seq: 3,
        objects: [makeObject("n1.c", "Forest", "z.bf")],
        movements: {
          fromEventSequence: "3",
          toEventSequence: "3",
          continuityMode: "replay-seek",
          events: [],
        },
      }),
      { delivery: "replay" },
    );
    expect(seek.applied).toBe(true);
    expect(seek.continuityMode).toBe("replay-seek");
    expect(seek.events).toHaveLength(0);
    expect(seek.objectVisualIds.get("n1.c")).toBeDefined();
  });

  test("preserves host VisualCardId on Meld merge and preserves identity across combat non-transfer events", () => {
    const reconciler = new MovementReconciler();

    const snap1 = makeSnapshot({
      revision: 1,
      seq: 1,
      objects: [
        makeObject("n1.gisela", "Gisela, the Broken Blade", "z.bf"),
        makeObject("n1.bruna", "Bruna, the Fading Light", "z.bf"),
        makeObject("n1.bear", "Grizzly Bears", "z.bf"),
      ],
    });
    const f1 = reconciler.reconcile(snap1);
    const giselaId = f1.objectVisualIds.get("n1.gisela")!;
    const bearId = f1.objectVisualIds.get("n1.bear")!;

    // Meld merge (two battlefield sources -> one melded destination) + combat declare-attacker
    // non-transfer event (sources only, destinations empty) in the same batch.
    const snap2 = makeSnapshot({
      revision: 2,
      seq: 2,
      objects: [
        makeObject("n1.brisela", "Brisela, Voice of Nightmares", "z.bf"),
        makeObject("n1.bear-2", "Grizzly Bears", "z.bf"),
      ],
      movements: {
        fromEventSequence: "1",
        toEventSequence: "2",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "2",
            batchId: "ev-meld",
            category: "zone",
            reason: "merge",
            sources: [
              {
                handle: "n1.gisela",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
              {
                handle: "n1.bruna",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [
              {
                handle: "n1.brisela",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            breaksContinuity: false,
          },
          {
            eventSequence: "2",
            batchId: "ev-combat",
            category: "combat",
            reason: "declare-attacker",
            sources: [
              {
                handle: "n1.bear",
                zone: "battlefield",
                ownerSeatId: SEAT_A,
                controllerSeatId: SEAT_A,
                visibility: "known",
              },
            ],
            destinations: [],
            breaksContinuity: false,
          },
        ],
        handleContinuity: [
          { previousHandle: "n1.bear", currentHandle: "n1.bear-2" },
        ],
      },
    });
    const f2 = reconciler.reconcile(snap2, { delivery: "stream" });
    expect(f2.objectVisualIds.get("n1.brisela")).toBe(giselaId);
    expect(f2.objectVisualIds.get("n1.bear-2")).toBe(bearId);
    expect(f2.events[1]?.sources[0]?.visualId).toBe(bearId);
  });
});
