/**
 * Viewer-safe movement continuity contract (`sources[] -> destinations[]`).
 *
 * Describes server-authorized gameplay transitions in viewer-scoped opaque
 * handles. Across concealed zones, opponent hands, unknown face-down cards, or
 * shuffled libraries, endpoints are strictly anonymous (`visibility: "anonymous"`,
 * `handle` and `stackHandle` omitted, `breaksContinuity: true`).
 */
import { z } from "zod";
import { amountSchema, identifierSchema } from "./primitives.ts";
import { playerDisplayTextSchema, playerHandleSchema } from "./player-primitives.ts";
import { PLAYER_ITEMS } from "./player-actions.ts";

export const playerMovementContinuityModeSchema = z.enum([
  "forward",
  "snapshot-reset",
  "replay-seek",
]);
export type PlayerMovementContinuityMode = z.infer<
  typeof playerMovementContinuityModeSchema
>;

export const playerMovementCategorySchema = z.enum([
  "zone",
  "battlefield-state",
  "combat",
  "creation",
  "relationship",
  "hidden",
  "stack",
]);
export type PlayerMovementCategory = z.infer<typeof playerMovementCategorySchema>;

export const playerMovementReasonSchema = z.enum([
  "draw",
  "cast-announce",
  "cast-commit",
  "resolve-permanent",
  "resolve-spell",
  "counter",
  "discard",
  "mill",
  "destroy",
  "sacrifice",
  "exile",
  "return-to-hand",
  "reanimate",
  "search",
  "put-top",
  "put-bottom",
  "tap",
  "untap",
  "transform",
  "turn-face-up",
  "turn-face-down",
  "declare-attacker",
  "declare-blocker",
  "combat-damage",
  "remove-from-combat",
  "token-created",
  "spell-copy-created",
  "copy-ceased",
  "attach",
  "detach",
  "control-change",
  "merge",
  "separate",
  "reveal",
  "conceal",
  "shuffle",
  "reorder",
  "zone-change",
]);
export type PlayerMovementReason = z.infer<typeof playerMovementReasonSchema>;

export const playerMovementZoneSchema = z.enum([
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
export type PlayerMovementZone = z.infer<typeof playerMovementZoneSchema>;

export const playerMovementVisibilitySchema = z.enum(["known", "anonymous"]);
export type PlayerMovementVisibility = z.infer<
  typeof playerMovementVisibilitySchema
>;

export const playerMovementPositionHintSchema = z.enum([
  "top",
  "bottom",
  "unknown",
]);
export type PlayerMovementPositionHint = z.infer<
  typeof playerMovementPositionHintSchema
>;

export const playerMovementEndpointSchema = z
  .strictObject({
    handle: playerHandleSchema.optional(),
    stackHandle: playerHandleSchema.optional(),
    zone: playerMovementZoneSchema,
    ownerSeatId: identifierSchema,
    controllerSeatId: identifierSchema.optional(),
    visibility: playerMovementVisibilitySchema,
    positionHint: playerMovementPositionHintSchema.optional(),
    count: z.number().int().positive().max(0xffffffff).optional(),
  })
  .refine(
    (ep) =>
      ep.visibility === "anonymous"
        ? ep.handle === undefined && ep.stackHandle === undefined
        : (ep.handle !== undefined || ep.stackHandle !== undefined) &&
          (ep.count === undefined || ep.count === 1),
    "Anonymous movement endpoints must omit handles; known endpoints require a handle or stackHandle and cannot specify batch count > 1.",
  );
export type PlayerMovementEndpoint = z.infer<typeof playerMovementEndpointSchema>;

export const playerMovementEventSchema = z
  .strictObject({
    eventSequence: amountSchema,
    batchId: playerDisplayTextSchema(128).refine((value) => value.length > 0),
    category: playerMovementCategorySchema,
    reason: playerMovementReasonSchema,
    sources: z.array(playerMovementEndpointSchema).max(PLAYER_ITEMS),
    destinations: z.array(playerMovementEndpointSchema).max(PLAYER_ITEMS),
    breaksContinuity: z.boolean(),
  })
  .refine(
    (ev) => ev.sources.length > 0 || ev.destinations.length > 0,
    "Movement event must specify at least one source or destination endpoint.",
  );
export type PlayerMovementEvent = z.infer<typeof playerMovementEventSchema>;

export const playerHandleContinuitySchema = z
  .strictObject({
    previousHandle: playerHandleSchema,
    currentHandle: playerHandleSchema,
  })
  .refine(
    (link) => link.previousHandle !== link.currentHandle,
    "Handle continuity link must map distinct handles.",
  );
export type PlayerHandleContinuity = z.infer<typeof playerHandleContinuitySchema>;

export const playerMovementBatchSchema = z
  .strictObject({
    fromEventSequence: amountSchema,
    toEventSequence: amountSchema,
    continuityMode: playerMovementContinuityModeSchema,
    coinFlipped: z.boolean().optional(),
    dieRolled: z.boolean().optional(),
    events: z.array(playerMovementEventSchema).max(PLAYER_ITEMS),
    handleContinuity: z
      .array(playerHandleContinuitySchema)
      .max(PLAYER_ITEMS)
      .optional(),
  })
  .refine((batch) => {
    const from = BigInt(batch.fromEventSequence);
    const to = BigInt(batch.toEventSequence);
    if (from > to) return false;
    if ((batch.coinFlipped || batch.dieRolled) &&
        (from === to || batch.continuityMode !== "forward")) return false;
    if (
      batch.continuityMode !== "forward" &&
      (batch.events.length > 0 || (batch.handleContinuity?.length ?? 0) > 0)
    ) {
      return false;
    }
    if (from === to && batch.events.length > 0) return false;
    for (let i = 0; i < batch.events.length; i += 1) {
      const seq = BigInt(batch.events[i]!.eventSequence);
      if (seq <= from || seq > to) return false;
      if (i > 0 && BigInt(batch.events[i - 1]!.eventSequence) > seq) return false;
    }
    if (batch.handleContinuity) {
      const prev = new Set<string>();
      const curr = new Set<string>();
      for (const link of batch.handleContinuity) {
        if (prev.has(link.previousHandle) || curr.has(link.currentHandle)) {
          return false;
        }
        prev.add(link.previousHandle);
        curr.add(link.currentHandle);
      }
    }
    return true;
  }, "Invalid movement batch sequence ordering or continuity invariants.");
export type PlayerMovementBatch = z.infer<typeof playerMovementBatchSchema>;

/** Validate movement batch cross-references against snapshot roster and active handles. */
export function validPlayerMovementBatch(
  batch: PlayerMovementBatch,
  throughEventSequence: string,
  objects: ReadonlySet<string>,
  stack: ReadonlySet<string>,
  roster: readonly string[],
): boolean {
  if (batch.toEventSequence !== throughEventSequence) return false;
  for (const ev of batch.events) {
    for (const ep of [...ev.sources, ...ev.destinations]) {
      if (!roster.includes(ep.ownerSeatId)) return false;
      if (ep.controllerSeatId !== undefined && !roster.includes(ep.controllerSeatId)) {
        return false;
      }
    }
  }
  for (const link of batch.handleContinuity ?? []) {
    if (!objects.has(link.currentHandle) && !stack.has(link.currentHandle)) {
      return false;
    }
  }
  return true;
}
