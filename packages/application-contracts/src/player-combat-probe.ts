import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import {
  playerBasisSchema,
  playerHandleSchema,
  rulesCountSchema,
} from "./player-primitives.ts";
import { playerCommandSchema, playerTargetSchema } from "./player-actions.ts";
import { samePlayerBasis } from "./player-decisions.ts";

export const playerCombatProbeRequestSchema = z.strictObject({
  viewerSeatId: identifierSchema,
  command: playerCommandSchema.refine(({ action }) =>
    action.kind === "choose" &&
      (action.response.kind === "attackers" || action.response.kind === "blockers")),
});
export type PlayerCombatProbeRequest = z.infer<typeof playerCombatProbeRequestSchema>;

const nonNegativeInt = z.number().int().nonnegative();

export const playerCombatReasonSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("duplicate-attacker"), attacker: playerHandleSchema }),
  z.strictObject({ kind: z.literal("illegal-attacker"), attacker: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("illegal-defender"),
    attacker: playerHandleSchema,
    defender: playerTargetSchema,
  }),
  z.strictObject({
    kind: z.literal("attacker-cap-exceeded"),
    assigned: nonNegativeInt,
    maximum: nonNegativeInt,
  }),
  z.strictObject({
    kind: z.literal("defender-cap-exceeded"),
    defender: playerTargetSchema,
    assigned: nonNegativeInt,
    maximum: nonNegativeInt,
  }),
  z.strictObject({
    kind: z.literal("forbidden-attack-parity"),
    forbidOdd: z.boolean(),
    assigned: nonNegativeInt,
  }),
  z.strictObject({ kind: z.literal("attack-requirement-unsatisfied") }),
  z.strictObject({ kind: z.literal("band-invalid"), bandIndex: nonNegativeInt }),
  z.strictObject({ kind: z.literal("unpayable-combat-tax") }),
  z.strictObject({ kind: z.literal("duplicate-blocker"), blocker: playerHandleSchema }),
  z.strictObject({ kind: z.literal("illegal-blocker"), blocker: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("illegal-block-target"),
    blocker: playerHandleSchema,
    attacker: playerHandleSchema,
  }),
  z.strictObject({
    kind: z.literal("blocker-cap-exceeded"),
    assigned: nonNegativeInt,
    maximum: nonNegativeInt,
  }),
  z.strictObject({
    kind: z.literal("attacker-blocker-cap-exceeded"),
    attacker: playerHandleSchema,
    assigned: nonNegativeInt,
    maximum: nonNegativeInt,
  }),
  z.strictObject({
    kind: z.literal("menace-deficit"),
    attacker: playerHandleSchema,
    required: nonNegativeInt,
    assigned: nonNegativeInt,
  }),
  z.strictObject({
    kind: z.literal("staged-minimum-unsatisfied"),
    attacker: playerHandleSchema,
  }),
  z.strictObject({ kind: z.literal("block-requirement-unsatisfied") }),
  z.strictObject({ kind: z.literal("invalid-declaration") }),
]);

export const playerCombatProbeSchema = z.strictObject({
  viewerSeatId: identifierSchema,
  basis: playerBasisSchema,
  decision: playerHandleSchema,
  requestId: identifierSchema,
  canSubmit: z.boolean(),
  requiresDeclaration: z.boolean().optional(),
  reasons: z.array(playerCombatReasonSchema).optional(),
  menaceDeficits: z.array(z.strictObject({
    attacker: playerHandleSchema,
    required: nonNegativeInt,
    assigned: nonNegativeInt,
    missing: nonNegativeInt,
  })).optional(),
  banding: z.strictObject({
    valid: z.boolean(),
    bandCount: nonNegativeInt,
    invalidBands: z.array(nonNegativeInt).optional(),
  }).optional(),
  remainingCaps: z.strictObject({
    maxAttackers: nonNegativeInt.optional(),
    maxBlockers: nonNegativeInt.optional(),
    defenderLimits: z.array(z.strictObject({
      defender: playerTargetSchema,
      remaining: nonNegativeInt,
    })).optional(),
    blockerLimits: z.array(z.strictObject({
      attacker: playerHandleSchema,
      remaining: nonNegativeInt,
    })).optional(),
  }).optional(),
  taxes: z.strictObject({
    generic: rulesCountSchema,
    whitePhyrexian: rulesCountSchema,
    life: rulesCountSchema,
    extraCostCount: nonNegativeInt,
    payable: z.boolean(),
  }).optional(),
  legalAttackers: z.array(z.strictObject({
    attacker: playerHandleSchema,
    defenders: z.array(playerTargetSchema),
    banding: z.boolean(),
    required: z.boolean(),
  })).optional(),
  legalBlockers: z.array(z.strictObject({
    blocker: playerHandleSchema,
    attackers: z.array(playerHandleSchema),
    maximumBlocks: nonNegativeInt,
    required: z.boolean(),
  })).optional(),
});
export type PlayerCombatProbe = z.infer<typeof playerCombatProbeSchema>;

export function validPlayerCombatProbe(
  answer: PlayerCombatProbe,
  request: PlayerCombatProbeRequest,
): boolean {
  const { action, basis, requestId } = request.command;
  return action.kind === "choose" &&
    answer.viewerSeatId === request.viewerSeatId &&
    samePlayerBasis(answer.basis, basis) &&
    answer.requestId === requestId &&
    answer.decision === action.decision;
}
