import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
import {
  playerBasisSchema,
  playerHandleSchema,
  rulesCountSchema,
} from "./player-primitives.ts";
import {
  PLAYER_ITEMS,
  playerActionSchema,
  playerCombatAllocationSchema,
  playerCommandSchema,
  playerManaColorSchema,
  playerManaSpendSchema,
  playerRestrictedManaSpendSchema,
  playerTargetSchema,
} from "./player-actions.ts";
import { samePlayerBasis } from "./player-decisions.ts";

const playerObjectCostKindSchema = z.enum([
  "tap",
  "untap",
  "reveal",
  "discard",
  "sacrifice",
  "return",
  "exile",
]);

const playerManaInputRangeSchema = z.strictObject({
  color: playerManaColorSchema,
  minimum: rulesCountSchema,
  maximum: rulesCountSchema,
  unrestricted: rulesCountSchema,
  restricted: z.array(playerRestrictedManaSpendSchema).max(PLAYER_ITEMS),
});

const playerManaBundleRangeSchema = z.strictObject({
  colors: z.array(playerManaColorSchema).min(1).max(6),
  minimum: rulesCountSchema,
  maximum: rulesCountSchema,
});

const nonNegativeInt = z.number().int().nonnegative();

const stagedTapSchema = z.strictObject({
  source: playerHandleSchema,
  ability: playerHandleSchema,
});

const probeHeader = {
  viewerSeatId: identifierSchema,
  basis: playerBasisSchema,
  requestId: identifierSchema,
};

export const playerDecisionProbeRequestSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    ...probeHeader,
    kind: z.literal("combat-damage"),
    decision: playerHandleSchema,
    assignments: z.array(playerCombatAllocationSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("object-cost"),
    source: playerHandleSchema.optional(),
    ability: playerHandleSchema.optional(),
    decision: playerHandleSchema.optional(),
    offerIndex: nonNegativeInt.optional(),
    selected: z.array(playerHandleSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("mana-step"),
    source: playerHandleSchema,
    ability: playerHandleSchema,
    selectedSpend: z.array(playerManaSpendSchema).max(6),
    selectedRestricted: z.array(playerRestrictedManaSpendSchema).max(PLAYER_ITEMS),
    costObjects: z.array(playerHandleSchema).max(PLAYER_ITEMS).optional(),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("mana-plan"),
    stagedTaps: z.array(stagedTapSchema).min(1).max(64),
    action: playerActionSchema,
    autoTap: z.boolean(),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("target-step"),
    source: playerHandleSchema,
    ability: playerHandleSchema.optional(),
    costOptionId: z.string().min(1).max(256).optional(),
    chosenX: nonNegativeInt.optional(),
    picked: z.array(playerTargetSchema).max(PLAYER_ITEMS),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("decision-check"),
    command: playerCommandSchema,
  }),
]);
export type PlayerDecisionProbeRequest = z.infer<typeof playerDecisionProbeRequestSchema>;

const damageAmountSchema = z.strictObject({
  source: playerHandleSchema,
  amount: z.string(),
});

const trampleDeficitSchema = z.strictObject({
  source: playerHandleSchema,
  blocker: playerHandleSchema,
  required: rulesCountSchema,
  assigned: rulesCountSchema,
  missing: rulesCountSchema,
});

const combatDamageReasonSchema = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("invalid-amount"), source: playerHandleSchema }),
  z.strictObject({ kind: z.literal("illegal-source"), source: playerHandleSchema }),
  z.strictObject({
    kind: z.literal("illegal-recipient"),
    source: playerHandleSchema,
    recipient: playerTargetSchema,
  }),
  z.strictObject({
    kind: z.literal("duplicate-assignment"),
    source: playerHandleSchema,
    recipient: playerTargetSchema,
  }),
  z.strictObject({
    kind: z.literal("incorrect-total"),
    source: playerHandleSchema,
    expected: rulesCountSchema,
    assigned: rulesCountSchema,
  }),
  z.strictObject({
    kind: z.literal("single-recipient-only-violation"),
    source: playerHandleSchema,
  }),
  z.strictObject({
    kind: z.literal("mixed-unblocked-and-ordinary-route"),
    source: playerHandleSchema,
  }),
  z.strictObject({
    kind: z.literal("insufficient-trample"),
    source: playerHandleSchema,
    blocker: playerHandleSchema,
    required: rulesCountSchema,
    assigned: rulesCountSchema,
  }),
]);

export const playerDecisionProbeSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    ...probeHeader,
    kind: z.literal("combat-damage"),
    decision: playerHandleSchema,
    canSubmit: z.boolean(),
    suggestedAssignments: z.array(playerCombatAllocationSchema),
    assignedTotals: z.array(damageAmountSchema),
    remainingDamage: z.array(damageAmountSchema),
    trampleDeficits: z.array(trampleDeficitSchema).optional(),
    reasons: z.array(combatDamageReasonSchema).optional(),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("object-cost"),
    complete: z.boolean(),
    canSubmit: z.boolean(),
    currentStepIndex: nonNegativeInt.optional(),
    currentStepKind: playerObjectCostKindSchema.optional(),
    currentStepCount: nonNegativeInt.optional(),
    remainingInCurrentStep: nonNegativeInt,
    totalRemaining: nonNegativeInt,
    perStepRemaining: z.array(nonNegativeInt),
    legalNextCandidates: z.array(playerHandleSchema),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("mana-step"),
    totalRequired: rulesCountSchema,
    remainingTotal: rulesCountSchema,
    canSubmit: z.boolean(),
    inputs: z.array(playerManaInputRangeSchema),
    outputBundle: playerManaBundleRangeSchema.optional(),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("mana-plan"),
    valid: z.boolean(),
    actions: z.array(playerActionSchema).optional(),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("target-step"),
    complete: z.boolean(),
    canSubmit: z.boolean(),
    remainingMin: nonNegativeInt,
    remainingMax: nonNegativeInt,
    legalNextTargets: z.array(playerTargetSchema),
  }),
  z.strictObject({
    ...probeHeader,
    kind: z.literal("decision-check"),
    canSubmit: z.boolean(),
  }),
]);
export type PlayerDecisionProbe = z.infer<typeof playerDecisionProbeSchema>;

export function validPlayerDecisionProbe(
  answer: PlayerDecisionProbe,
  request: PlayerDecisionProbeRequest,
): boolean {
  return (
    answer.kind === request.kind &&
    answer.viewerSeatId === request.viewerSeatId &&
    samePlayerBasis(answer.basis, request.basis) &&
    answer.requestId === request.requestId
  );
}
