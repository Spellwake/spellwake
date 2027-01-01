import { describe, expect, test } from "bun:test";
import {
  playerMovementBatchSchema,
  playerMovementCategorySchema,
  playerMovementContinuityModeSchema,
  playerMovementEndpointSchema,
  playerMovementEventSchema,
  playerMovementReasonSchema,
  playerMovementZoneSchema,
  validPlayerMovementBatch,
  type PlayerMovementBatch,
} from "./player-movements.ts";

const SEAT_A = "00000000-0000-4000-8000-000000000001";
const SEAT_B = "00000000-0000-4000-8000-000000000002";
const FOREIGN_SEAT = "00000000-0000-4000-8000-000000000099";

describe("player movement continuity wire contract", () => {
  test("accepts all locked categories, continuity modes, zones, and 38 reasons", () => {
    expect(playerMovementContinuityModeSchema.options).toEqual([
      "forward",
      "snapshot-reset",
      "replay-seek",
    ]);
    expect(playerMovementCategorySchema.options).toEqual([
      "zone",
      "battlefield-state",
      "combat",
      "creation",
      "relationship",
      "hidden",
      "stack",
    ]);
    expect(playerMovementZoneSchema.options).toEqual([
      "library",
      "hand",
      "battlefield",
      "graveyard",
      "stack",
      "exile",
      "command",
      "sideboard",
      "outside",
    ]);
    expect(playerMovementReasonSchema.options).toHaveLength(38);
  });

  test("validates 1:1, 0:1 creation, 1:many Mutate/Meld split, many:1 merge, and 1:0 cessation", () => {
    const batch: PlayerMovementBatch = {
      fromEventSequence: "10",
      toEventSequence: "12",
      continuityMode: "forward",
      events: [
        // 0 -> 1 token creation
        {
          eventSequence: "11",
          batchId: "ev-11-1",
          category: "creation",
          reason: "token-created",
          sources: [],
          destinations: [
            {
              handle: "n1.tok-1",
              zone: "battlefield",
              ownerSeatId: SEAT_A,
              controllerSeatId: SEAT_A,
              visibility: "known",
            },
          ],
          breaksContinuity: false,
        },
        // 1 -> 2 Mutate/Meld separation
        {
          eventSequence: "11",
          batchId: "ev-11-2",
          category: "relationship",
          reason: "separate",
          sources: [
            {
              handle: "n1.merged-1",
              zone: "battlefield",
              ownerSeatId: SEAT_A,
              controllerSeatId: SEAT_A,
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "n1.part-a",
              zone: "graveyard",
              ownerSeatId: SEAT_A,
              visibility: "known",
            },
            {
              handle: "n1.part-b",
              zone: "graveyard",
              ownerSeatId: SEAT_A,
              visibility: "known",
            },
          ],
          breaksContinuity: false,
        },
        // 2 -> 1 merge
        {
          eventSequence: "12",
          batchId: "ev-12-1",
          category: "relationship",
          reason: "merge",
          sources: [
            {
              handle: "n1.mutator",
              stackHandle: "n1.stack-1",
              zone: "stack",
              ownerSeatId: SEAT_A,
              controllerSeatId: SEAT_A,
              visibility: "known",
            },
            {
              handle: "n1.host",
              zone: "battlefield",
              ownerSeatId: SEAT_A,
              controllerSeatId: SEAT_A,
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "n1.merged-2",
              zone: "battlefield",
              ownerSeatId: SEAT_A,
              controllerSeatId: SEAT_A,
              visibility: "known",
            },
          ],
          breaksContinuity: false,
        },
        // 1 -> 0 copy ceased
        {
          eventSequence: "12",
          batchId: "ev-12-2",
          category: "creation",
          reason: "copy-ceased",
          sources: [
            {
              stackHandle: "n1.copy-1",
              zone: "stack",
              ownerSeatId: SEAT_B,
              controllerSeatId: SEAT_B,
              visibility: "known",
            },
          ],
          destinations: [],
          breaksContinuity: true,
        },
      ],
      handleContinuity: [
        { previousHandle: "n1.island-old-1", currentHandle: "n1.island-new-1" },
        { previousHandle: "n1.island-old-2", currentHandle: "n1.island-new-2" },
      ],
    };

    const parsed = playerMovementBatchSchema.parse(batch);
    expect(
      validPlayerMovementBatch(
        parsed,
        "12",
        new Set([
          "n1.tok-1",
          "n1.part-a",
          "n1.part-b",
          "n1.merged-2",
          "n1.island-new-1",
          "n1.island-new-2",
        ]),
        new Set(),
        [SEAT_A, SEAT_B],
      ),
    ).toBe(true);
  });

  test("rejects anonymous endpoints carrying any linkable handle or stackHandle", () => {
    expect(
      playerMovementEndpointSchema.safeParse({
        handle: "n1.leaked",
        zone: "hand",
        ownerSeatId: SEAT_B,
        visibility: "anonymous",
        count: 1,
      }).success,
    ).toBe(false);

    expect(
      playerMovementEndpointSchema.safeParse({
        stackHandle: "n1.leaked-stack",
        zone: "library",
        ownerSeatId: SEAT_B,
        visibility: "anonymous",
      }).success,
    ).toBe(false);

    // Valid anonymous opponent draw batch (count: 3, zero handles)
    expect(
      playerMovementEndpointSchema.safeParse({
        zone: "library",
        ownerSeatId: SEAT_B,
        visibility: "anonymous",
        positionHint: "top",
        count: 3,
      }).success,
    ).toBe(true);

    // Known endpoint MUST carry at least one handle or stackHandle, and count fits u32
    expect(
      playerMovementEndpointSchema.safeParse({
        zone: "battlefield",
        ownerSeatId: SEAT_A,
        visibility: "known",
      }).success,
    ).toBe(false);

    expect(
      playerMovementEndpointSchema.safeParse({
        zone: "library",
        ownerSeatId: SEAT_B,
        visibility: "anonymous",
        count: 0x1_0000_0000,
      }).success,
    ).toBe(false);
  });

  test("rejects empty endpoints, non-monotonic sequences, non-forward events, and foreign seats", () => {
    expect(
      playerMovementEventSchema.safeParse({
        eventSequence: "2",
        batchId: "ev-2-1",
        category: "zone",
        reason: "zone-change",
        sources: [],
        destinations: [],
        breaksContinuity: false,
      }).success,
    ).toBe(false);

    // Out-of-order event sequences
    expect(
      playerMovementBatchSchema.safeParse({
        fromEventSequence: "1",
        toEventSequence: "3",
        continuityMode: "forward",
        events: [
          {
            eventSequence: "3",
            batchId: "ev-3-1",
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
            batchId: "ev-2-1",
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
        ],
      }).success,
    ).toBe(false);

    // Non-forward mode with events is rejected
    expect(
      playerMovementBatchSchema.safeParse({
        fromEventSequence: "5",
        toEventSequence: "5",
        continuityMode: "replay-seek",
        events: [
          {
            eventSequence: "5",
            batchId: "ev-5-1",
            category: "hidden",
            reason: "shuffle",
            sources: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                count: 40,
              },
            ],
            destinations: [
              {
                zone: "library",
                ownerSeatId: SEAT_A,
                visibility: "anonymous",
                count: 40,
              },
            ],
            breaksContinuity: true,
          },
        ],
      }).success,
    ).toBe(false);

    // Foreign seat rejected by validPlayerMovementBatch
    const validShape = playerMovementBatchSchema.parse({
      fromEventSequence: "4",
      toEventSequence: "5",
      continuityMode: "forward",
      events: [
        {
          eventSequence: "5",
          batchId: "ev-5-1",
          category: "hidden",
          reason: "shuffle",
          sources: [
            {
              zone: "library",
              ownerSeatId: FOREIGN_SEAT,
              visibility: "anonymous",
              count: 40,
            },
          ],
          destinations: [
            {
              zone: "library",
              ownerSeatId: FOREIGN_SEAT,
              visibility: "anonymous",
              count: 40,
            },
          ],
          breaksContinuity: true,
        },
      ],
    });
    expect(
      validPlayerMovementBatch(
        validShape,
        "5",
        new Set(),
        new Set(),
        [SEAT_A, SEAT_B],
      ),
    ).toBe(false);
  });
});

test("only moving forward can signal a die roll or coin flip", () => {
  const batch = { fromEventSequence: "1", toEventSequence: "2", events: [],
    continuityMode: "forward", coinFlipped: true, dieRolled: true };
  expect(playerMovementBatchSchema.parse(batch)).toEqual(batch);
  for (const patch of [{ continuityMode: "snapshot-reset" }, { continuityMode: "replay-seek" },
    { toEventSequence: "1" }, { coinFlipped: "heads" }, { dieRolled: 6 }]) {
    expect(playerMovementBatchSchema.safeParse({ ...batch, ...patch }).success).toBe(false);
  }
});
